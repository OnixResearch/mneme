# Speech, pages and editable-ink evaluation

Issue [#56](https://github.com/OnixResearch/mneme/issues/56), active change
[`evaluate-capture-workflows`](../openspec/changes/evaluate-capture-workflows/proposal.md).
The [recorded qualification](#recorded-qualification) separates production
lifecycle checks from inference and physical capture. The generated controls do
not qualify a recognizer or authorize a default change.

## Native commands

```sh
mneme eval capture generate --directory /private/new-controls
mneme eval capture freeze --corpus /private/corpus/corpus.json \
  --truth /private/corpus/truth.private.json --profile /private/profile.json \
  --source /path/to/exact-integrated-source --destination /private/freeze.json
mneme eval capture run --corpus /private/corpus/corpus.json \
  --truth /private/corpus/truth.private.json --freeze /private/freeze.json \
  --source /path/to/exact-integrated-source --directory /private/new-run
mneme eval capture lifecycle --fixtures fixtures/evaluation \
  --source /path/to/exact-integrated-source --directory /private/new-lifecycle
mneme eval capture decide --report /private/new-run/report.json \
  --lifecycle-report /private/new-lifecycle/report.json --decision defer \
  --actor operator-name --reason 'Observed failures or missing evidence' \
  --destination /private/new-decision.json
```

`generate`, `freeze`, `run`, `lifecycle` and decisions require new destinations.
Generate also writes `profile.control.json` and an empty dedicated configuration
directory, so its corpus can be frozen/run immediately in the explicitly
deterministic lane without a model or invented missing-tool success.
Only `run --resume` recovers an incomplete run in its originally claimed output
directory. A held-out freeze is single-use; changing an arm needs a new named
profile/freeze. Copying a freeze must not be used to conceal a repeated exposed
comparison. Its on-disk claim is local custody, not a global tamper-proof ledger.

Before creating a run or claiming a freeze, `run` verifies the exact original
bytes in both splits, including originals the selected arm will not process.
Intake checks the bytes again before use. Changed input is a preflight refusal,
not a model failure; an input that changes after preflight still cannot enter
recognition under its old digest.

Asset paths are always resolved relative to the corpus manifest directory.
For example, from the generated corpus directory, `--corpus corpus.json`
works for both `freeze` and `run`; its parent resolves to the working directory.
The same canonical path confinement and digest checks apply as for an absolute
manifest path.

`run` exits nonzero for deterministic controls, incomplete/unavailable evidence
or unmet quality thresholds, **after retaining the report**. `lifecycle` exits
zero only when every observed case passes. An infrastructure error is a CLI
error, never a passing report. Decisions are attributed records; even
`change-default` does not edit settings. `continue`/`change-default` require a
complete real held-out arm and a passing lifecycle report from the same build.
Decision admission checks the frozen asset population for both audio and a page
or PDF, and re-evaluates configured runtime limits on every attempt. A passing
summary cannot fill in a missing measurement.

## Corpus, independent truth and privacy

Use a private directory outside Git for originals, truth, reports and scratch
workspaces. No capture corpus file can name an executable. Corpus version 1:

```json
{
  "version": 1,
  "identity": "private-notebook-2026-11",
  "license": "private; caller has permission; do not redistribute",
  "generator": null,
  "assets": [
    {"id":"a01","path":"originals/a01.wav","sha256":"EXACT_64_LOWERCASE_HEX","modality":"audio","split":"development"},
    {"id":"p01","path":"originals/p01.jpg","sha256":"EXACT_64_LOWERCASE_HEX","modality":"page","split":"held-out"}
  ]
}
```

Digest placeholders above explain the schema; generate computes real digests
and private operators supply exact original-file SHA-256. Paths are canonical
relative paths contained within the corpus root. Supported modalities:
`audio`, `page`, `pdf`, `ink`. IDs are opaque bounded alphanumeric/hyphen names,
not transcript text. Duplicate bytes across splits are refused. Limits: at most
1,000 originals, 256 MiB/file and 8 MiB manifest/truth/profile; product admission
may impose tighter modality bounds. Reports/recovery reads are capped at
256 MiB. Oversized scoring work remains unscored, not a zero error rate.

Independent `truth.private.json` has version, corpus identity, `author`,
`method` and one case for **every** asset. A case has `asset`, `transcript`,
`labels`, `technical`, `numbers`, `segments`, `queries`, `corrections`.
Example case, after independently reviewing the original:

```json
{
  "asset":"a01", "transcript":"Use Rust task 17", "labels":["technical","numbers","fragmented-speech"],
  "technical":["Rust"], "numbers":["17"],
  "segments":[{"id":"s1","text":"Use Rust task 17","order":0,"formula":false,
    "location":{"kind":"audio","start-ms":100.0,"end-ms":2100.0,"channel":0}}],
  "queries":["Rust"],
  "corrections":[{"target":"s1","replacement":"Use Rust task 19 reviewed","query":"19 reviewed"}]
}
```

Locations are original audio milliseconds/channel, original normalized page
regions (`kind:region`, zero-based `page`, `x/y/width/height`), or exact ink
`kind:strokes`, `page`, `layer`, `strokes` IDs. Orders are unique across a case,
including all PDF pages. Formula labels live on independent segments. A
correction targets its independent region/interval/stroke set, not guessed model
offsets. Queries and correction replacements are evaluator-only input. A query
is plain words: quotes, a term starting with `-` or `/`, `OR` and the
`tag:`/`path:`/`file:`/`line:`/`task:` fields are search syntax and are refused,
so a query means exactly what production search matches.

Freeze reads truth to validate its schema and digest. Initial inference does
not deserialize truth. It receives only original bytes through the production
engine header and operator-selected configuration. After all initial jobs
finish, the evaluator loads truth, scores raw outputs and explicitly corrects
selected segments. Reprocessing never receives those correction tasks.
Reports/workspaces contain private expected and observed content; publication
requires a separate privacy review. Input separation is not a sandbox against a
malicious operator-supplied executable with filesystem access.

### Required population for real quality qualification

The selected split needs nonempty independently transcribed audio plus pages,
each with locations, a query and a correction task. Its independent labels must
cover the following matrix. A label is a claim about a corpus item that the
operator must check; the evaluator cannot establish natural handwriting from
its filename or label.

| Family | Required independent labels |
| --- | --- |
| Audio | `technical`, `numbers`, `fragmented-speech`, `silence`, `noise`, `overlapping-speech-limit` |
| Pages/PDF | `cursive`, `print`, `code`, `equation`, `strikeout`, `margin`, `page-order`, `rotated`, `poor-photo` |
| Ink controls | retained editable original, stable stroke IDs, move/erase/undo, old revision reads and forget barriers |

An overlap limit is retained as such; it is not a speaker-separation claim.
Settings are selected on development examples before opening held-out outputs.
Missing population/labels cannot support a positive default decision.

`generate` creates 20 originals, split equally between development and held-out:
eight PCM silence/noise/fragmented-tone/mixed-tone controls; eight original
bitmap/vector print, connected-print, rotated and degraded image controls; two
two-page PDFs; two editable ink documents. Geometry/PCM are newly authored CC0;
no third-party font/recording is embedded. Every asset's exact digest is in the
generated manifest. Connected print is **not human cursive**, tones are **not
natural speech**, and generated controls intentionally cannot qualify the full
real-modality population. Use caller-supplied authorized natural examples for
those claims; do not relabel the controls as physical/model evidence.

## Frozen profile and real adapters

Version 1 profile:

```json
{
  "version":1, "arm":"whisper-paddle-heldout-v1", "lane":"real-inference",
  "split":"held-out", "repetitions":1,
  "configuration":"/private/config-initial",
  "reprocess-configuration":"/private/config-reprocess",
  "allowed-vocabulary":["Mneme","Rust","PaddleOCR-VL"],
  "hardware-note":"operator records actual runtime/accelerator containment, not a model-name inference",
  "thresholds":{
    "max-audio-wer":0.2, "max-page-cer":0.15, "max-page-wer":0.25,
    "max-technical-error":0.1, "max-number-error":0.1, "max-silence-words":0,
    "min-coverage":0.9, "min-region-iou":0.5, "max-seek-error-ms":250.0,
    "max-reading-order-error":0.05, "max-formula-cer":0.2,
    "min-product-success":1.0, "max-real-time-factor":null,
    "max-stable-text-ms":null, "max-peak-worker-bytes":null,
    "max-human-correction-ms":null
  }
}
```

These are explicit example preregistration thresholds, not observed results or
a claim that the corpus meets them. Choose and retain the actual profile before
the held-out run. `deterministic-lifecycle` is the other lane; it invokes the
clearly labeled protocol-control worker and never authorizes model decisions.

Use production `recognizer.json` for pinned whisper.cpp and `handwriting.json`
for official PaddleOCR-VL v1.6; PDF import additionally uses the production
`page-renderer.json`. See [voice notes](voice-notes.md) and the handwriting
worker/surface documentation delivered with #52. Speech `prompt` must equal
`allowed-vocabulary` joined with comma-space. A prompt is not an answer field.
Missing/invalid configurations produce unavailable attempts; no raw VLM or
network substitute is silently used. faster-whisper, Parakeet and Qwen require
actual production adapters before a separately named arm can compare them.

Freeze retains both config directories, actual recognizer definitions and
file/model/runtime/adapter/preprocessing/decoding identities. It also binds the
executed CLI SHA-256, Cargo.lock SHA-256, exact engine Git source/revision and
toolchain-file SHA-256. The same binary/engine must run freeze, inference and
lifecycle. A rebuild requires a new freeze. Reprocessing always dispatches a
distinct job suffix, even for unchanged settings; a changed configuration is
retained as a distinct phase, not reported as the original pipeline.

## Reports and accounting

`new-run` retains `freeze.json`, atomic `report.json`, synced `attempts.jsonl`,
an exclusive `run.lock`, and isolated `workspaces/ASSET-REPETITION/` with capture
receipt, agent-session config and the actual workspace. Import bytes are checked
against the corpus digest. Ink reports retain both input SHA-256 and actual
production-canonical JSON SHA-256, without pretending whitespace is immutable
through canonical admission. Output digests bind raw machine text, not human
corrections. Exact segment byte spans, original media locations, block metadata,
provider telemetry and job progress are retained.

Every planned initial/reprocess attempt is reserved before intake; incomplete
rows remain explicitly unsettled/unavailable. `denominator` includes them all.
Five disposition counts include partial/refused/unavailable/failed attempts;
`unit-attempt-denominator`, `unknown-unit-attempts`, charged invocations and
progress remain separately visible. A source that committed but lost its intake
receipt is not silently imported again. `--resume` recovers its same run and
does not implicitly authorize uncertain inference retries. Lifecycle controls
exercise a separate explicit retry after process death.

In the local deterministic CLI probe `mneme-capture-resume.3ECjOJ`, the runner
was stopped after the first capture committed, while its initial attempt was
still unsettled. A competing `run --resume` was refused by the live output lock
without changing the report. After killing the runner, the probe withheld the
intake receipt to model its loss. Recovery reported interrupted intake rather
than importing again; the workspace still held one working note and the
original's exact SHA-256. The denominator stayed at 20. The final report's
SHA-256 is `c04a13ba4f1ffde807984fe59a927e532f88360fa36b888ae46391c2fba6fb1e`.

Quality includes WER, CER, contiguous technical phrase/number occurrence misses,
truth search queries the recognized text does not hold, silence/noise
hallucinated words, missed regions, located-output source precision,
independently expected-region recall, mean IoU, page-first reading-order
inversion fraction, per-region whitespace-folded formula CER and maximum audio
boundary error. Empty references have undefined error rates, not
zero. Unmatched formula truth contributes deletion errors. Numeric target
scoring is literal, not a claim of semantic numeric normalization.

The scorer is `mneme.capture-scorer/3`, and every freeze binds its identity:

- Words are lowercased whitespace tokens with edge ASCII punctuation trimmed,
  except edge `_`/`-` and a leading `.`; so `complaint.` and `2015.` match
  `COMPLAINT` and `2015`, and `.env` keeps its dot. CER compares the same
  normalized words joined by single spaces, so a reference written in capitals
  (LibriSpeech) is not an error on every letter.
- Location matching first pairs units one-to-one by overlap at the
  `min-region-iou` threshold, so one result cannot cover two expected regions
  of its own size. An expected region or stroke set still unmatched is then
  located by the smallest strictly larger recognized unit that covers at least
  that threshold of it, so one recognized paragraph locates the words or lines
  it holds. Time intervals have no such rule; seek error stays measured against
  the recognizer's own boundaries. Text never decides whether a unit was
  located. Source precision counts distinct located recognized units; mean IoU
  covers one-to-one pairs only, because a word and a paragraph have no
  comparable overlap. A recognizer that returned one region for the whole page
  would locate every word in it: coverage cannot detect over-large regions when
  the truth is finer than the output.
- A correction targeting a finer unit replaces, inside the recognized passage
  that holds it, the run of as many tokens as the target has words that reads
  closest to the target, keeping the passage's other text, as a reader would
  edit it. A formula inside a larger unit is scored against the closest part of
  that unit.
- Reading order compares only expected units with an authored `order`. Truth
  whose source gives no reading order (COCO annotation order) omits it, and the
  measure is then not evaluable rather than scored against a guess.
- A query is held when the selected recognized text contains each of its words
  as a lowercase substring, which is how production search matches. Search
  cannot find words the recognizer never wrote, so an unheld query is counted
  in `query-misses` and its vault search, location and agent selection are not
  product checks. Whatever recall returns for it must still be unique, rooted
  in the capture and navigable. Deterministic lanes, whose recognizer is known
  to write their queries, fail when the query is not held.

Scorer 1 (case-sensitive raw CER, trailing periods kept, one-to-one matching
only) was used by the natural held-out run of 2026-11-18. There, word-level
COCO truth could never pair with paragraph-level recognized regions, so every
page region and both word corrections counted as missed, and capitalized
LibriSpeech references gave a CER near 0.84 beside a WER of 0.06. Scorer 2
added the normalization and finer-unit location above but still failed a
product check when a writer's misspelling was absent from correctly recognized
text. Both reports are retained as scored; the
[recorded qualification](#recorded-qualification) separates those scorer
effects from recognizer results.

Runtime has actual witnessed job wall time and audio real-time factor. Unknown
worker memory/CPU/GPU, human correction time and file-run stable-text latency
are null with reasons. Recovered jobs whose earlier wall time was not witnessed
do not acquire an invented timing. `correction-edit-operations` is a minimum
Unicode edit distance, **not human seconds or keystrokes**. Raw provider scores
are telemetry, never calibrated confidence. Missing optional threshold
measurements keep qualification inconclusive.

Actual dictation measurements are separately produced by
`mneme dictation qualify` from #55: one paced continuous online stream, per-event
wall time, first provisional, finalized utterance latencies, transcript and
resource snapshots with their source/config identities. Keep that named report
alongside capture evidence. File transcription duration must never fill a
dictation stable-text field. The capture report leaves it unknown rather than
joining unbound external measurements or pretending repeated file inference is
streaming.

## Recorded qualification

The candidate `c49cb3c` (engine `753edaab21e30923a9eb69488075ac51a55a2b91`)
ran `mneme eval capture lifecycle` with a complete report: all 26 checks
passed. The executable SHA-256 was
`0c73b6c486be620647e56ab43c29e43df542c052125d96c825135ccbd9fdf18c`.
In addition to the individual recognition and custody suites, the controls
exercised voice and page capture → exact search → correction → reprocess,
ink edits and forget fences, interrupted/superseded work, and originals above
2 MiB transferred across two independent workspaces.

These are deterministic lifecycle controls, not independent human scoring or
physical capture. The [handwriting receipt](handwriting-pages.md#recorded-qualification)
records the real PaddleOCR executions and the scoring limitations of the
notebook experiment. The [paced dictation pilot](live-dictation.md#paced-file-pilot)
missed its final-latency threshold. Neither result authorizes a default change.

### Integrated deterministic replay

On app `568b7df` with engine `c0d4105`, a fresh pinned-shell build of
`mneme` (`44a93a8f8445aed2cdcfd9ad0e7e833bbc8706ca956b4662dbf8419789e5ee8f`)
passed all 26 checks in `eval capture lifecycle`. The separate `generate`,
`freeze` and `run` lane generated 20 controls, froze 10 development originals
for initial and reprocess attempts, and retained every planned row:
16 complete, zero partial, one refused, one unavailable and two failed. Its
nonzero exit is expected for a deterministic control: it is not evidence of
model quality. `decide` refused both `continue` and `change-default`, and
retained a report-bound `defer` without changing settings.

The original reports remain local: `mneme-capture-exact.O4sWfW`,
`lifecycle/report.json` (`d7fa6fb1…`) and `decision.rdKI5N/run/report.json`
(`08cb360e…`), with `decision.rdKI5N/defer.json` (`6fac94b2…`). Separate
probes refused cross-split duplicate bytes, changed withheld truth, and a
different executable before creating a run. The unpatched runner did start
18 jobs under a development freeze after a held-out original changed; that
run is retained separately as `original-drift.7s8Z81`.

The patched `mneme` (`588b4c3d2b85b2930e44b5b76296c7f7791526600c6997dfe1871281bca7f9eb`)
refused a changed held-out audio digest and a non-regular replacement before
creating a run or consuming its freeze. Its lifecycle replay again passed all
26 checks. See `preflight-cli.LKPAyC` under the same local run directory;
`lifecycle/report.json` SHA-256 is
`2160760ccd2b4b742216f790ba4342fc164ad5a4a75c51a3e51ac463c47c58fd`.

The same binary separately refused a one-byte change to a private copy of the
pinned Whisper model and a thread-count change to its `recognizer.json`. Both
returned the artifact-identity diagnostic (exit 2), before creating a run or
consuming the freeze. The local controls are in `mneme-frozen-identity.yySgj3`,
with freeze SHA-256 `f9fab4083bf61d64627f493bbf56d2d52f8e5cfdd99bf1a577972c02cd99f720`.
The first model probe timed out with a 15-second outer deadline; the retained
refusal is from the longer bounded probe. No inference ran in these controls.
Natural corpus and physical evidence remain open.

### Public development pilot

The local `mneme-public-capture.rUgZhK` corpus used two public Sherpa-ONNX
demonstration clips with upstream transcripts, generated silence and noise,
and the first sorted School Notebooks EN test image
(`en_hw2022_01_11.jpg`, dataset revision
[`8f4edc0`](https://huggingface.co/datasets/ai-forever/school_notebooks_EN/tree/8f4edc041879a2e0162401ee1754a7555b660c6a)).
Its independent COCO annotations supplied 248 word boxes, with reading order
derived by sorting the 28 line groups top to bottom and words left to right.
Audio extent labels refer to the whole clip, not independently timed speech
boundaries. These public samples are development material, not an unseen
comparison or a representative notebook corpus. The corpus, withheld truth,
input preparation and original bytes stay outside Git.

The debug-build arm from app `98e7ab3`, engine `c0d4105`, had a predeclared
23-minute unit limit in a loopback-only network namespace, under an 8 GiB
memory cap with no swap. Freezing took 5 min 47 s. The unit timed out after
three initial audio attempts completed, before any page result and before
scoring. All ten planned rows remained recorded: three complete and seven
unsettled/unavailable. The retained `evidence.xnBGDP` freeze SHA-256 is
`328e28add49d207af9438f833dec912da40e0de479984c435ac821c8119b520e`;
the incomplete report SHA-256 is
`37482cc8e86fed1640ed4f4f6d1b41a37f50a1929fd00240f3c27cd5d07f268e`.
This deadline failure is not a PaddleOCR refusal: the page attempt had not
settled. The earlier basename refusal also remains recorded separately.

The separately frozen `whisper-paddle-public-packaged-v1` arm used the same
corpus, thresholds and model settings with the optimized Nix package from the
same app and engine revisions. It executed whisper.cpp 1.8.4 with `ggml-base.en`
and Silero VAD, and the official PaddleOCR-VL 1.6 `doc_parser` pipeline
with PaddleOCR 3.7.0, PaddleX 3.7.2, PaddlePaddle 3.2.1 and CPU llama.cpp
0.9.0. The freeze binds the executed binary (`9cc6b48e…`), both configurations,
runtime files, weights, preprocessing and scorer 3. No vocabulary hints were
used. There were ten settled attempts and ten charged units: eight complete,
two partial, zero refused, unavailable or failed. Admitted original digests
matched for every attempt.

| Original | WER | Other observed quality | Initial / reprocess job wall time |
| --- | ---: | --- | ---: |
| Read speech, 6.625 s | 0/18 (0%) | 400 ms clip-boundary error | 15.18 / 1.28 s |
| Read speech, 16.715 s | 3/48 (6.25%) | 50% located-output precision; 1,435 ms clip-boundary error | 49.29 / 3.49 s |
| Generated silence | Not defined | No hallucinated words | 0.21 / 0.05 s |
| Generated noise | Not defined | No hallucinated words | 0.11 / 0.28 s |
| Notebook photograph | 38/249 (15.26%) | CER 111/1,449 (7.66%); all six number occurrences; 1.72% order inversions | 172.76 / 69.69 s |

Initial and reprocess raw output digests agreed for all five originals. Both
page jobs published one page but the official pipeline reported 5/7 detected
blocks, so both attempts are **partial**. The independent word-box matcher
located 248/248 annotated regions; this does not make the two missing detected
blocks complete. Neither audio sample met the frozen 250 ms seek threshold,
which was scored against whole-clip bounds rather than independently timed
utterances. The longer clip had two recognized spans and only one reference
interval. These are not calibrated seek or segmentation measurements.

All 84 observed product checks passed, including vault and agent search at
retained audio/page locations, deduplicated evidence roots, stale-edit refusal and
both selected corrections surviving reprocessing and reopen. The separate
deterministic lifecycle run passed 26/26 checks with the same build. The
packaged systemd unit ran for 14 min 51 s in the same CPU-only, loopback-only,
8 GiB/no-swap profile; whole-unit peak memory was 3,898,507,264 bytes (3.63 GiB).
Job times are loaded-host observations. Worker-only resource usage, human
correction time and streaming stable-text latency were not measured.

The decision is **defer**. The CLI refused `continue` and `change-default`
and retained an attributed decision bound to the real report and passing
lifecycle. This development population lacks the required fresh held-out
speech/page label families; no defaults changed. Private replay inputs, raw
attempts, launcher arguments and checksummed reports are retained under the
local `~/.cache/mneme-bench/capture-production.ZtnASu` receipt directory.
Packaged freeze SHA-256 `15c02736c9923c253530b22425c846b52afed0644aa31421745b28115c57176a`,
run `694497309b01701da127994bbf40ef4bb8958998e36d1dd0ba4f482d170d0746`,
lifecycle `dde3d929093b698dce5755257cec14edfe4eae88a725b64ac709e89e9f63e9c1`,
decision `03daee95da3966f1d4f0093f2713c0b9970588b78ebf3aa80f6f34e19e0bdc31`.

The separate decision-admission unit controls reproduced two fail-open cases:
a self-consistent audio-only population and a missing required runtime
measurement could keep a passing summary. After the fix, the decision rejected
those cases, over-budget latency and memory, and a mismatched executable or
engine in the lifecycle build. The tests also accepted the matching synthetic
control at the exact configured runtime bounds. These are decision-contract
tests, not additional held-out recognizer results.

### Packaged lifecycle replay on the integration subject

The Linux Nix package from `205de78`, engine `c0d4105`, ran
`mneme eval capture lifecycle --fixtures <candidate>/fixtures/evaluation
--source <candidate> --directory <new-private-run>` and passed all 26 checks.
The run used a fresh home and network namespace with no external interfaces.
It exercised production storage, jobs, capture search/correction/reprocessing,
and signed folder exchange, including an original over 2 MiB. No model or
physical device was exercised by this replay. The local
`capture-packaged-lifecycle.QYZk5s` receipt records the executed arguments,
report and package binding. Report SHA-256:
`a61a564f87f40f70fefbee4c7697a3f620cc737a082328d93ca234193f1d8f30`.

### Host qualification audit on `aspen3` (2026-12-10, engine `921ec40`)

On `mneme-core@921ec40`, deterministic capture evaluation gates were re-run on
an isolated binary copy: `eval capture lifecycle` passed **26/26** checks,
`mneme-eval` `capture::` unit tests passed **15/15**, and the deterministic
control lane (`eval capture generate`, `freeze`, `run`, and `decide --decision
defer`) retained all planned control rows and emitted a lifecycle-bound `defer`
decision.

A fresh real-inference held-out arm (task 1.8) could **not** be executed on
`aspen3` because the required runtime binaries and unseen natural corpora are
not present:
- Cached weights remain on disk (`ggml-base.en.bin`, `ggml-small.bin`,
  `ggml-silero-v5.1.2.bin`, `ggml-silero-v6.2.0.bin`, `PaddleOCR-VL-1.6-GGUF`,
  `mmproj`, `PP-DocLayoutV3`, `PaddleOCR-VL-1.6`, and `PP-LCNet_x1_0_doc_ori`).
- Missing runtimes: `whisper-cli` is not installed in PATH or `/nix/store`,
  and `~/.cache/mneme-media-runtimes/ocr/.venv/bin/python` points to a
  garbage-collected Nix store Python
  (`/nix/store/cny6mhn7k1jaj10nj9ix86mzkh6wai1g-python3-3.12.15/bin/python3.12`).
- Missing unseen held-out corpus and physical evidence: no independently
  authored held-out natural speech + handwriting corpus covering the required
  label matrix (`technical`, `numbers`, `fragmented-speech`, `silence`,
  `noise`, `overlapping-speech-limit`; `cursive`, `print`, `code`, `equation`,
  `strikeout`, `margin`, `page-order`, `rotated`, `poor-photo`) or human
  correction-time / physical capture measurements exists on this host.

All prior negative/partial results remain retained honestly; `evaluate-capture-workflows`
remains unarchived.

### Phase 20 hardware and runtime readiness audit on `aspen3` (2026-12-10)

| Change | Prerequisite | `aspen3` status | Blocker / next step |
| --- | --- | --- | --- |
| `add-native-ink` | ELAN active stylus + Wayland (`niri`) | **Hardware present**: `/proc/bus/input/devices` exposes `ELAN9008:00 04F3:451C Stylus` and `ELAN9008:00 04F3:451C` | Ready for interactive Wayland session stylus sweep + pressure/tilt receipt (not executable headlessly). |
| `add-live-dictation` | `sherpa-onnx-online-websocket-server` + streaming venv | **Blocked**: `sherpa-onnx` / `sherpa-onnx-online-websocket-server` missing from `PATH`; `~/.cache/mneme-media-runtimes/streaming/.venv/bin/python` is a broken symlink to GC'd `/nix/store/cny6mhn7k1jaj10nj9ix86mzkh6wai1g-python3-3.12.15/bin/python3.12` | Provision pinned `sherpa-onnx` server binary or rebuild the streaming venv against live Nix Python. |
| `add-handwriting-pages` | PaddleOCR-VL v1.6 runtime + `whisper-cli` + held-out corpus | **Blocked**: cached weights exist, but `whisper-cli` is missing and `~/.cache/mneme-media-runtimes/ocr/.venv/bin/python` is a broken symlink to the same GC'd Nix Python | Restore `whisper-cli` + OCR venv and supply an unseen natural held-out corpus. |
| `add-android-media` | Android SDK/NDK (`javac`, `aapt2`, `apksigner`, `d8`) + ADB device | **Blocked**: `adb` is installed, but `adb devices -l` reports 0 attached devices and `javac`, `aapt2`, `apksigner`, `d8`, `sdkmanager`, Android SDK/NDK are absent | Provision Android build toolchain and attach an Android device (or AVD) for `tools/build-mneme-android.sh --verify`. |
| `evaluate-capture-workflows` | Consolidated real-inference + physical capture receipts | **Blocked on above** (deterministic lifecycle `26/26` and unit tests `15/15` pass) | Re-run real held-out arm and consolidate receipts once the above runtimes/devices are provisioned. |

## Parent integration and verification commands

Integrate page/ink/speech source and the exact reviewed engine pin first; this
worktree intentionally does not copy another worker's files or edit engine pins.
Then, from the pinned Nix environment, parent runs:

```sh
nix develop -c cargo test --locked -p mneme-eval capture::
nix develop -c cargo run --locked -p mneme-cli --bin mneme -- eval capture --help
nix develop -c cargo run --locked -p mneme-cli --bin mneme -- eval capture generate --directory /tmp/mneme-capture-controls-new
nix develop -c cargo run --locked -p mneme-cli --bin mneme -- eval capture freeze --corpus /tmp/mneme-capture-controls-new/corpus.json --truth /tmp/mneme-capture-controls-new/truth.private.json --profile /tmp/mneme-capture-controls-new/profile.control.json --source . --destination /tmp/mneme-capture-control-freeze-new.json
nix develop -c cargo run --locked -p mneme-cli --bin mneme -- eval capture run --corpus /tmp/mneme-capture-controls-new/corpus.json --truth /tmp/mneme-capture-controls-new/truth.private.json --freeze /tmp/mneme-capture-control-freeze-new.json --source . --directory /tmp/mneme-capture-control-run-new
nix develop -c cargo run --locked -p mneme-cli --bin mneme -- eval capture lifecycle --fixtures fixtures/evaluation --source . --directory /tmp/mneme-capture-lifecycle-new
nix develop -c cargo run --locked -p mneme-cli --bin mneme -- eval run --fixtures fixtures/evaluation --required acceptance/required-capabilities.json --report /tmp/mneme-capture-acceptance.json
nix develop -c node scripts/openspec.mjs validate evaluate-capture-workflows --strict --no-interactive
```

Run real `freeze`/`run`/`decide` using the same built `mneme` executable, private
independent natural audio/page truth and exact production configuration. Keep
negative/inconclusive reports. Parent performs full Rust/Nix/Octet and engine
proof checks, updates global plan/controller inventories and source-bound
receipts, and archives only after actual evidence. A native UI/physical capture
claim additionally needs the real surface and source playback/display proof.

The observed development OCR runtime inventory and 4 GiB CPU-only containment
are operator-owned inputs, not held-out results. The production page worker may
start its own pinned private loopback server rather than use an already-running
development server; parent must contain the actual job, not infer containment
from another process's health response. Pen-capable host hardware inventory is
not pressure/tilt proof; finger pressure on the phone is not active-stylus proof.

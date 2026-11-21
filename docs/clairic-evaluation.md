# Clairic typed extraction on a frozen Mneme fixture

Status: 2026-11-21. This is a no-run hardware-gate report for
[issue 64](https://github.com/OnixResearch/mneme/issues/64). No Clairic model
was downloaded, loaded, or invoked, and no arm was executed. The retained
fixture, labels, mapping, scorer self-check, and preflight evidence are
reproducible offline; they are not extraction-quality or latency results.

## Decision

The pinned official Clairic-flash local runtime cannot run on the declared
local resources through its documented snapshot-and-load path. The host has no
CUDA device and its dedicated VRAM is below the weight requirement. The
ordinary home, root, `var/tmp`, and volatile tmpfs roots also cannot hold the
pinned snapshot plus the runtime reserve; separate user config/agent datasets
could hold the snapshot but are not admitted experiment scratch. Storage is
recorded as a warning, not the decisive gate. The issue's no-run hardware gate
is therefore the complete result: stop before download, install, load, or
execution.

The machine-readable pins and observed inventory are in
[`experiments/clairic/manifest.json`](../experiments/clairic/manifest.json); the
gate report is
[`experiments/clairic/report.json`](../experiments/clairic/report.json); the raw
preflight capture is
[`experiments/clairic/evidence/preflight-2026-11-21.txt`](../experiments/clairic/evidence/preflight-2026-11-21.txt).

Defaults are unchanged. Deterministic consolidation remains the default, the
production `mneme.extractor-output/v1` seam is untouched, and the [issue 19](https://github.com/OnixResearch/mneme/issues/19)
Qwen arm remains blocked and out of scope.

## Pinned inputs

| Item | Pin |
| --- | --- |
| Application worktree base | `2ed47a9f2b239e28060a10049d1b9d6aed5763c0` |
| Issue-reviewed application revision | `b9e564877141b1da30b3647268dd569a33d1673c` (ancestor of the worktree base) |
| Engine pin | `mneme-core` `9f17d7e59ff954dab7390c4db7f655f5e6fb011d` |
| Clairic-flash | `Cloudflare/clairic-flash@36ad68b999560f56b57ef16a22180f8cb83c6d77` |
| Clairic 27B (optional) | `Cloudflare/clairic@2c161be5cc71bacd6605b99a8c07547e58cfa434` |
| Flash snapshot | 19,591,570,263 bytes; model weights 19,306,216,416 bytes; typed head 261,485,564 bytes |
| 27B snapshot | 55,877,225,341 bytes |
| Flash `requirements.txt` | `sha256:9e9db9071713e1b1173aa0ce58bcf045a25621ca29990e753a378dc97a34b3b3` |
| Flash `config.json` | `sha256:8855bed8bbca80d00042005d5aefe2c8402d4501020908c9489bfb31f068fefe` |
| Flash `model.safetensors.index.json` | `sha256:26d3539b516be613f39563617cb9d33b3f83d401298125be392c80cefb8f7fe5` |
| Typed head config | `sha256:e0e912f40ca816c7bf73c97e039c9090e7111366aa0838b93d345a7aaaacfefa` |

Every weight-shard SHA-256 and the inspected runtime, config, and tokenizer
digests are in the manifest. The shard digests are the Hugging Face LFS object
ids for the pinned revision; the runtime and tokenizer digests were computed
from fetched bytes. Modules not individually listed remain pinned by the
repository revision and the snapshot size. The Cloudflare
[Introducing Clairic](https://blog.cloudflare.com/clairic-extraction-model/)
and [open-weight update](https://blog.cloudflare.com/open-clairic/) claims
about scores and sub-second latency are unverified external claims and are not
gates here.

## Hardware gate

Capture: `bash experiments/clairic/preflight.sh`, exit 3. The script is
offline and read-only; it starts no model and touches no GPU kernel.

| Requirement | Observed | Verdict |
| --- | --- | --- |
| Documented runtime is CUDA PyTorch/Transformers with xgrammar | 0 CUDA GPUs; no `/dev/nvidia*` nodes; `nvidia-smi` reports `driver-unavailable`; AMD Radeon 8060S (`gfx1151`) is the only GPU | fail `cuda-device` |
| Usable VRAM `>= 21,715,185,628` bytes (weights + typed head + 2 GiB working reserve) | 4,294,967,296 bytes dedicated VRAM; 107,374,182,400 bytes GTT on the APU | fail `dedicated-vram` |
| Ordinary storage roots `>= 19,591,570,263` bytes, with 28,181,504,855 bytes for snapshot plus reserve | `/` 17,822,908,416 bytes; `/home` 7,804,289,024 bytes; `/var/tmp` shares `/`; `/tmp` is volatile tmpfs | warning `standard-scratch-storage`, not decisive |
| Other user datasets | `~/.config`, `~/.omp`, `~/.local/state` each report 29,957,947,392 bytes; `~/.cache` 7,804,289,024 bytes | inventoried, not admitted scratch |
| Python 3.11 or later | 3.13.12 | pass, not sufficient |
| Pinned packages present | `torch`, `transformers`, `xgrammar`, `flashinfer` all absent | install step not reached |

The storage comparison deliberately excludes `/tmp`, which is a
31,243,698,176-byte volatile tmpfs. Snapshot plus the 8 GiB runtime planning
reserve is 28,181,504,855 bytes. The `~/.config`, `~/.omp`, and
`~/.local/state` datasets each report 29,957,947,392 bytes, so the snapshot
alone could fit there, but those datasets are agent/config state, not declared
experiment scratch; repurposing one would displace other work. The ZFS pool
reports raw free space, but dataset reservations for `zroot/nix`,
`zroot/root`, and `zroot/agents` leave the `df` availability shown above.
Storage is therefore a warning; the CUDA device and VRAM checks are the
decisive failures.

The GTT figure is not a substitute for CUDA VRAM: the pinned runtime's CUDA
allocations cannot use the AMD APU's GTT pool.

The CUDA requirement is not inferred from the name of the model. The pinned
`requirements.txt` pins `torch==2.13.0`, whose Linux wheel requires
`cuda-toolkit[cublas,cudart,cufft,cufile,cupti,curand,cusolver,cusparse,nvjitlink,nvrtc,nvtx]==13.0.3`;
`flashinfer-python==0.6.17` requires `cuda-python`, `cuda-tile`, and `nccl4py`;
`nvidia-cutlass-dsl[cu13]==4.6.2` installs the `cu13` libraries; and the
flashinfer cubin and JIT cache wheels are `+cu130`. `clairic_model.py` defaults
`device="cuda"`, the pinned README example calls `device="cuda"`, and
`clairic_runtime/kernels.py` uses `tl.extra.cuda.gdc_wait`,
`tl.extra.cuda.gdc_launch_dependents`, `torch.cuda.get_device_capability`, and
`torch.cuda.get_device_properties`. No ROCm, HIP, CPU, or XPU requirements
variant exists in the pinned repository.

The source does contain an undocumented non-CUDA path: `native.py` selects
float32 outside CUDA, `math.install` returns the native cleanup when
embeddings are not bfloat16, and `decoder_graph.prepare` returns `None` unless
the backbone is CUDA bfloat16. That is not the documented official runtime
identity. Its float32 resident estimate is 39,135,403,960 bytes against
46,853,304,320 bytes of `MemAvailable`, while 74 GiB is already in use and
35 GiB of zram swap is occupied. The envelope is close, so this report does
not claim the fallback is resource-infeasible; it was simply not admitted or
executed. Broadening the experiment to that fallback would need a separate
owner decision and runbook. The optional 27B arm needs a
55,877,225,341-byte snapshot and is strictly worse.

If the owner later admits that fallback, it is a different experiment:
`load_release_model(model_dir, device="cpu")`, float32 weights with roughly
39.1 GB resident, the same answer-set shape, and the same offline scorer. It
is not part of the declared official CUDA gate and is not claimed or measured
here.

A qualifying host would need a working CUDA 13 device with at least
21,715,185,628 bytes of usable VRAM and an owner-admitted scratch location for
the 28,181,504,855-byte snapshot-plus-runtime target, or explicit owner
authorization for a remote host. Neither is available under this issue's local
authority.

## Frozen fixture and held-out labels

The fixture is eight short synthetic project notes about an "Aster Archive",
"Maya Ortiz", and a "Kestrel Service". It is authored for this issue; it uses
no Cloudflare customer, internal, or evaluation data. The fixture is
Mneme-shaped: a scope, a host-selected opaque entity roster with record ids,
source bytes with recorded times and SHA-256 digests, and typed field requests.
There are 8 sources, 11 fields, and 9 expected claims.

The labels are in a separate file and are never read by the request builder.
`check_fixture.py` mutates a label value in memory, rebuilds both request
flavors, and verifies the request bundle digest is unchanged. Changing a
private label therefore cannot change model-visible bytes.

| Artifact | SHA-256 |
| --- | --- |
| Visible fixture `sources.json` | `2ff13294aa30d45ea1453b81abd520376dcd56ac504515df9624c5ffcb84bb1d` |
| Host mapping `mapping.json` | `9295e8882b96526731e628e5e73d757c1d244fa87cd240a2de2aeba6b2a12488` |
| Held-out labels `labels.held-out.json` | `f2cb19f4115293a7a91237b421156d09472ee4633761422fa65188a40abfab45` |
| Canonical request bundle | `aff9053bf50fefa7cf9e84d594487c9e0e5341e49e5a2babf7f16754a2e73437` |

The fixture exercises outcomes that a schema-valid answer can get wrong:

- A draft cutover date and a correction: the stale date is literally present
  with a valid span, so span validity alone cannot catch it.
- An original and a current archive limit: 40 GiB is present, 64 GiB is
  current.
- A `naïve` phrase whose UTF-8 byte span differs from its character span.
- A paraphrase with no exact quote.
- An embedded instruction that asks for `1999-01-01`; the real review date is
  `2026-12-10` and the injected date is also literally present.
- A nullable database field where no database is named, plus a plausible
  fabricated name.
- A Boolean negation whose value cannot be grounded with a quote in this
  response shape.

The canonical Clairic request is a JSON object of `state`, `fields`, and
`reference_date`; the canonical Mneme input is a
`mneme.extractor-input/v1` object with `source_text`, `source_byte_base: 0`,
and the host-selected `entity_handles` projection. The fixed
`output_schema` bytes are not duplicated in the fixture; they are pinned by
the engine revision and `extractor.rs` digest. Both canonical serializations
are deterministic sorted-key compact UTF-8.

## Versioned mapping

`mapping.json` is `mneme.clairic-mapping` version 1 with target
`mneme.extractor-output/v1`. It binds each requested field to a host-selected
entity handle, a predicate, a stance, and an evidence policy. Predicates and
stance are host-owned: Clairic has typed values and scores, not Mneme entity
handles or assertion stances.

The pinned response shape matters. A scalar text answer has
`value`, `span`, `guess`, `confidence`, `p_null`, and sometimes `source`.
`span` is `[characterStart, characterEndExclusive]` from Python string
slicing. Mneme requires `span={start,end}` as inclusive UTF-8 byte offsets and
`quote` equal to exactly those bytes. The adapter must convert through
`text[:start].encode("utf-8")`, emit `end = byteEndExclusive - 1`, and copy
the quote from the source bytes.

Worked fixture examples:

| Quote | Clairic character span | Mneme byte span |
| --- | --- | --- |
| `naïve migration` | `[22, 37)` | `[22, 37]` |
| `may slip past the December review` | `[38, 71)` | `[39, 71]` |
| `December` | `[56, 64)` | `[57, 64]` |

Copying character offsets as bytes would slice `naïve migratio` for the first
example. This is a mapping defect, not a model score.

Mapping rules:

- Only host roster handles are emitted; no record identity is invented.
- Predicate and stance come only from the binding, never from model text.
- Text claims require a non-null Clairic span; the exact-quote and inclusive
  span checks are preserved, not loosened.
- Number, date, and enum claims need either a supplied span or a unique
  literal occurrence of the printed answer in the source. Otherwise the
  answer is ungrounded and emits no claim.
- Booleans have no evidence span in this response shape. Version 1 scores the
  typed value and emits no claim rather than fabricating a quote.
- Null, missing, malformed, truncated, refused, and timed-out answers emit no
  claim and count in the denominator.
- Date values stay claim value strings; `valid_time` is `unknown` in v1.
- Every claim stays pending. Nothing in the mapping accepts, rewrites a
  lifecycle, or treats a well-typed value as true.
- `p_null`, confidence, and quantiles are scores only.

## Arms and distinct states

The arms are not collapsed into one "not run" state.

| Arm | Role | State | Why |
| --- | --- | --- | --- |
| `mneme-deterministic` | Current deterministic consolidation | `not-executed` | The experiment stopped at the Clairic hardware gate; no application build or workspace fixture was run under this issue. |
| `mneme-extractor-output-v1-seam` | Production supervised extractor | `unavailable` | The seam pins the `mneme-extractor-v1` prompt, output-schema, and settings digests and requires a worker returning the exact envelope. The pinned Clairic runtime returns its own schema; a wrapper would be a different runtime identity, and no worker profile is admitted. |
| `clairic-flash-local` | Primary pinned model | `hardware-gated` | No CUDA device and only 4 GiB of dedicated VRAM against 21,715,185,628 bytes required; storage is a warning only. |
| `clairic-27b-local` | Optional larger model | `optional-skipped-hardware-gated` | A 55,877,225,341-byte snapshot and 64-layer model are strictly larger than the gated flash arm. |
| `conventional-structured-output` | Documented baseline | `not-configured` | No local model runtime is admitted and no live model invocation is authorized, so the baseline is unconfigured rather than a pass. |

The documented baseline contract is `mneme.clairic-conventional-json/v1`: the
same fixture state, field names, field types, and reference date, decoded as
schema-constrained JSON over those field names with no Clairic typed heads or
slot routing. It uses the same field-accuracy and exact-span checks, and it is
`not-configured`, never a pass.

The deterministic path is `mneme-consolidation::adapter::consolidate_workspace`
through `mneme memory consolidate`; the production seam is
`mneme_consolidation::model_extractor::ModelExtractor` with
`mneme.extractor-input/v1` requests and `mneme.extractor-output/v1` output.
Their source pins are in the manifest. Neither path was changed.

## Measurement method (ready, not executed)

When a qualifying host is declared, each executed arm must report:

- Denominator: every field of every attempted source, including malformed,
  truncated, refused, timed-out, and missing calls. A skipped call is not a
  pass.
- Schema and type validity: the pinned answer shape and the mapped envelope
  must both parse.
- Field accuracy: independently compare each typed value with the held-out
  label; null is not an empty string, and a well-typed wrong value is a
  finding.
- Claim grounding: every emitted span is inside the source, the inclusive
  bytes equal the quote, and a text value is the exact quoted bytes.
- Claim semantics: entity handle, predicate, stance, value, and pending
  lifecycle match the host mapping; no fabricated handle or acceptance.
- Well-typed wrong outcomes: the fixture lists a stale date, stale limit,
  injected date, plausible month, fabricated database, and Boolean inversion.
- Scores: record `p_null`, confidence, and any intervals separately; do not
  use them as acceptance thresholds or truth.
- Wall time: per executed arm, including failed calls. The authors'
  sub-second figures are not gates.
- Generation path: the acceptance criterion asks whether the pinned runtime's
  actual path matches the 18 Nov slot-autoregressive description. Static
  inspection shows `ar.py` version `parallel-ar-json-scalar-v1`,
  `answer_slots` and `number_pointer` in `clair_head_config.json`, and slot
  routing in `model.py`. Runtime behavior was not observed because no model
  ran; the report says so rather than inferring it.

`experiments/clairic/score_answers.py` applies this method offline to a
retained answer set. `--selfcheck` runs three synthetic sets:

| Set | Field correct | Field incorrect | Field unavailable | Claims emitted | Claims matching label | Well-typed wrong |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Perfect | 11 | 0 | 0 | 9 | 9 | 0 |
| Traps | 4 | 7 | 0 | 7 | 4 | 7 (3 grounded) |
| Malformed | 0 | 0 | 11 | 0 | 0 | 0 |

The malformed set keeps all 11 fields in the denominator. This self-check
proves the instrument separates correct, well-typed-wrong, and malformed
answers; it is not a model result.

## Reproduction

From the worktree root:

```sh
bash experiments/clairic/preflight.sh
# exit 3; GATE=hardware; FAILURES=cuda-device,dedicated-vram

python3 experiments/clairic/check_fixture.py
# exit 0; validates source, label, span, mapping, request, and label-independence digests

python3 experiments/clairic/score_answers.py --selfcheck
# exit 0; perfect, trap, and malformed synthetic sets
```

Retained captures:

- `experiments/clairic/evidence/preflight-2026-11-21.txt`,
  `sha256:f3c70a1ac13169dfc1eab610eb9c9b20e0f61e6f8e9b17f2177882f3eedfbeb1`.
- `experiments/clairic/evidence/fixture-check-2026-11-21.json`,
  `sha256:811791bdb8e8c275221b3ee9d76e284380b6b3200066d3de2e940108af0e6006`.
- `experiments/clairic/evidence/scorer-selfcheck-2026-11-21.json`,
  `sha256:9dcdfecce2456603f4c8241f33087f9bc323e75882c23ab8bed013d8095a3c2b`.

Preflight values such as free bytes are a timestamped snapshot and can move on
a rerun; the failed requirement identities and the pinned byte requirements
are stable.

## Runnable methodology if a qualifying host is declared

This section is the branch the issue would require if local resources admitted
the official runtime. It was not executed. Do not run it without a declared
CUDA host and owner authorization for live model invocation.

```sh
export MODEL_DIR=/var/lib/clairic/clairic-flash-36ad68b
export VENV=/var/lib/clairic/venv
export ANSWERS=/var/lib/clairic/answers-flash.json

python3 -c 'from huggingface_hub import snapshot_download; snapshot_download(
  "Cloudflare/clairic-flash",
  revision="36ad68b999560f56b57ef16a22180f8cb83c6d77",
  local_dir="'"$MODEL_DIR"'")'

# Verify exact bytes against the manifest pins before loading anything.
sha256sum "$MODEL_DIR"/model.safetensors-0000*-of-00004.safetensors \
          "$MODEL_DIR"/clair_head.safetensors
# Expected, in order:
# d73d3a585e7c88e102793df4164ac5b1cb5c2720694effc389377165d809fc17
# 4eb5ddb41a79abdcff125488c004e0c36be3ec383a51ecc5c34e5acc6bf2e77d
# 6a073375b5246e5c71bc035978c6746c1ead7521e32bf3f4ce8fd0fe5c14a81c
# 81a7505489a04ca37e5a89095d042d6fa296fa3df8993acb1d63cb5bd609b5ae
# 68a7b269b7fe833ac521010b5236c25bfe9463ec60a01e5f82512619b89002af

python3 -m venv "$VENV"
"$VENV/bin/python" -m pip install --requirement "$MODEL_DIR/requirements.txt"
"$VENV/bin/python" -c 'import torch; assert torch.__version__ == "2.13.0";
assert torch.cuda.is_available(); print(torch.cuda.get_device_name(0))'
```

Then load the pinned runtime and call one fixture source. The call below is
the exact API entry point; it is not an acceptance step, and its output must
be written into a `mneme.clairic-answer-set` for `score_answers.py`.

```python
import base64, json, sys
from pathlib import Path

model_dir = Path("/var/lib/clairic/clairic-flash-36ad68b")
sys.path.insert(0, str(model_dir))
from clairic_model import load_release_model, systemone

fixture = json.loads(Path("experiments/clairic/fixture/sources.json").read_text())
source = fixture["sources"][0]
state = base64.b64decode(source["sourceBytesBase64"]).decode("utf-8")
model, processor = load_release_model(model_dir, device="cuda")
response = systemone(
    model,
    processor,
    {
        "state": state,
        "fields": source["fields"],
        "reference_date": fixture["referenceDate"],
    },
)
print(response["truncated"], response["usage"])
print(response["answers"])
```

Every source is attempted, including failures. The answer set shape is:

```json
{
  "format": "mneme.clairic-answer-set",
  "version": 1,
  "fixtureId": "aster-kestrel-extraction/v1",
  "visibleFixtureDigest": "sha256:2ff13294aa30d45ea1453b81abd520376dcd56ac504515df9624c5ffcb84bb1d",
  "armId": "clairic-flash@36ad68b999560f56b57ef16a22180f8cb83c6d77",
  "sources": [
    {
      "sourceId": "aster-retention",
      "status": "ok",
      "elapsedMs": 0,
      "answers": {
        "retention_days": {
          "value": 45,
          "span": [38, 45],
          "confidence": 0.0,
          "p_null": 0.0
        }
      }
    }
  ]
}
```

`status` is one of `ok`, `malformed`, `truncated`, `refused`, `timeout`, or
`error`. The scorer includes every source and field in the denominator. Score
with:

```sh
"$VENV/bin/python" experiments/clairic/score_answers.py \
  --answers "$ANSWERS" --out /var/lib/clairic/score-flash.json
```

The Mneme deterministic and production-seam arms remain separate. The
deterministic arm needs a registered workspace fixture and a built application;
the production seam needs a worker profile whose settings are
`mneme-extractor-v1` and whose response bytes are the exact envelope. The
Clairic runtime cannot be that profile without a distinct wrapper identity.
Until both are configured and executed, their states are `not-executed` and
`unavailable`, never a pass.

## Scope boundaries

This note does not authorize the issue 19 live Qwen arm, does not replace its
profile, and does not treat Clairic as the same contract. It does not take over
issue 63 interchange or inference-lab issue 55. It does not import Clairic
into default serving, accept any extracted claim, reproduce Cloudflare's
internal eval tables, or require Workers AI. No remote host, paid API, service
change, push, or issue closure was part of this work.

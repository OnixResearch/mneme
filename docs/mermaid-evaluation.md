# Merman and pele-rs Mermaid evaluation

Status: measurement complete, **NO ADOPTION** (2026-11-21).
[Mneme #65](https://github.com/OnixResearch/mneme/issues/65) asked whether
either headless Rust Mermaid engine should back richer preview or HTML/PDF
export. The measured answer is no: neither engine is a drop-in under Mneme's
current bounds, refusal and writer contracts, and neither removes the host-side
admission gate. The local flowchart/sequence parser and Iced canvas remain the
default. This is a measurement note, not an optional-change registration and
not a production dependency.

The corpus, runner, pinned-backend preparation and Pele harness live under
[`experiments/mermaid/`](../experiments/mermaid/). The run reported here used
25 cases and two repetitions per case/arm: 202 measured case-arm results, all
deterministic, 129 rendered and 73 refused.

## Non-goals

- No browser, JavaScript runtime, Node renderer in the desktop/export path, or
  upstream repository script was run. The measurement driver invokes only the
  two native binaries under a process cutoff.
- No production adoption, no engine dependency in `mneme-desktop`, no change to
  `SOURCE_LIMIT`, `LINE_LIMIT`, `ITEM_LIMIT`, the fallback policy or either
  writer.
- No full Mermaid parity claim, no pixel oracle, no PDF/HTML integration and no
  Android claim. Layout algorithms differ by design; SVG identity across
  engines is not an acceptance test.

## Pinned inputs

| Input | Pin / identity |
| --- | --- |
| Merman | [`8fbe226a7072ea4da9895e5d760f93a38cb59ff0`](https://github.com/Latias94/merman/commit/8fbe226a7072ea4da9895e5d760f93a38cb59ff0), `merman-cli 0.10.0`, Mermaid `12.3.0` compatibility |
| Merman build | `cargo build --release --locked -p merman-cli --no-default-features --features svg,diagram-flowchart,diagram-sequence`; binary SHA-256 `ca053ac1e869c136f226d045f9cada0661e113055667003b41baabc1c524caa0` |
| Pele | [`37e044be98ea91431ac4f3f4de78bd1f55e9f4c8`](https://github.com/vijayksingh/pele-rs/commit/37e044be98ea91431ac4f3f4de78bd1f55e9f4c8), crate `pele-rs 0.3.0`, upstream Pele `458322a5b8abb1ae57ddf127c32017ab9fb14a92` |
| Pele harness | `experiments/mermaid/harness/pele-main.rs`; binary SHA-256 `59e65a89a501952184a73e37a2bbba854389623780fa9f94fb39cf703a7ddec5` |
| Mneme baseline | [`2ed47a9f2b`](https://github.com/OnixResearch/mneme/tree/2ed47a9f2b); `crates/mneme-desktop/src/preview/rich/diagram.rs` with 16 KiB, 128-line and 64-item limits, unchanged by this experiment |
| Corpus | `experiments/mermaid/cases.json`, SHA-256 `5e5fb816182c9a60f7aab91183867fa5f142b99ec379d3241a1e270e667f687b` |
| Measured report | `/tmp/mermaid-eval/final-report.json` from the command below, SHA-256 `25079dd82a3e5d938a6e63fe347c017d278817767ca576c935dd12f89e201a45`; host-specific timing artifact, not a committed contract |

The corpus reuses the accepted flowchart and sequence cases from
`fixtures/evaluation/ui/rich.json` and the parser tests, then adds boundaries
(16,384 bytes, 128 lines, 64 nodes, exact 16 MiB), over-limit cases, unsupported
kinds, malformed input, and two hostile-looking labels. The exact sources and
generators are data, not executable test scripts.

The current contract is in
[`diagram.rs`](../crates/mneme-desktop/src/preview/rich/diagram.rs),
[`rich.json`](../fixtures/evaluation/ui/rich.json) and the
[`rich-rendering`](../openspec/specs/rich-rendering/spec.md) and
[`export-publish`](../openspec/specs/export-publish/spec.md) baselines. The
accepted cases reproduce the existing fixture/test inputs exactly; generated
cases exercise only documented limits.

## Protocol

Each invocation receives one source on stdin and is wrapped as:

```sh
/usr/bin/time -f %M -o RSS \
  prlimit --as=1073741824 --cpu=7 --nofile=256 -- \
  timeout --signal=KILL --kill-after=1s 5s \
  BACKEND …
```

Merman also receives `--resource-profile constrained`,
`--runtime deterministic`, `--operation-timeout-ms 5000` and its own resource
overrides; the Pele harness uses `Engine::render_source_bounded`, the entry
point carrying Pele's independent 16 MiB source-byte budget. Output is capped
at 64 MiB by the runner. Two repetitions must agree on exit class, SVG
SHA-256 and first stderr line; timings are excluded from that comparison.
A separate 1 ms cutoff probe kills both backends with exit 137, proving the
outer cutoff is independent of any engine limit.

The report's `protocol` object records `executedUpstreamScripts: false` and
`browserUsed: false`.

## Accepted and boundary cases

Medians of two runs. Elapsed time includes process startup; peak RSS is GNU
time's `%M` in KiB. SVG bytes are the complete output, not the source.

| Case | Source | Mneme | Merman SVG | Merman ms / RSS | Pele SVG | Pele ms / RSS |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| accepted flowchart shapes | 57 B | drawing | 31,912 | 20.5 / 16,680 | 2,199 | 17.3 / 8,648 |
| accepted flowchart LR thick | 48 B | drawing | 33,193 | 14.9 / 16,864 | 2,292 | 17.5 / 8,792 |
| accepted sequence messages | 111 B | drawing | 22,679 | 16.1 / 14,456 | 2,985 | 12.5 / 8,780 |
| accepted sequence note right | 74 B | drawing | 22,282 | 14.5 / 14,536 | 2,694 | 13.4 / 8,748 |
| boundary source 16,384 B | 16,384 B | drawing | 30,174 | 10.0 / 16,392 | 1,479 | 10.1 / 9,448 |
| boundary 128 lines | 903 B | drawing | 30,174 | 10.2 / 16,804 | 1,479 | 10.6 / 9,540 |
| boundary 64 nodes | 623 B | drawing | 123,069 | 13.1 / 17,672 | 29,079 | 12.0 / 9,944 |

Merman's larger SVG is expected: it emits Mermaid-compatible CSS, marker
definitions and HTML labels (five `<foreignObject>` elements for the accepted
flowchart). Pele emits plain SVG text and CSS variables.

All four accepted shapes and all three boundaries rendered deterministically on
both backends. The same accepted sources also render through Merman's
constrained profile (1 MiB default source limit) and through its `resvg-safe`
consumer pipeline; the profile and pipeline affect limits/formatting, not
admission for these cases.

## Unsupported, malformed and unsafe cases

| Case | Mneme current contract | Merman minimal | Pele 0.3.0 |
| --- | --- | --- | --- |
| `classDiagram` | source + `unsupported Mermaid diagram kind` | refused: `Unsupported diagram type: classDiagram` | rendered |
| `gantt` | source + unsupported reason | refused: `Unsupported diagram type: gantt` | refused without a clock: `Host did not supply a clock`; rendered with a fixed host clock |
| `sequenceDiagram A->B` | source + malformed reason | rendered | rendered |
| `flowchart TD A -->` | source + malformed reason | refused, no stdout | refused, no stdout |
| `flowchart XX` | source + malformed reason | refused, no stdout | refused, no stdout |
| empty source / unknown kind | source + malformed or unsupported reason | refused, no stdout | refused, no stdout |
| `click A "javascript:alert(1)"` | source + malformed reason | rendered; no script, `javascript:` or event attribute in the SVG | rendered; no script, `javascript:` or event attribute in the SVG |
| `<script>` in a node label | source + malformed reason | rendered; no script or event attribute in the SVG | rendered; no script or event attribute in the SVG |

Two separate Merman feature builds were measured for the unsupported kinds:

- adding `diagram-class` to the minimal feature set renders `classDiagram` as
  18,472 bytes (SVG SHA-256
  `30182dc2b9a4b36a33408fc401461d1df565ce6bef7b338dad4f4ac698dfaa7b`,
  identical on two runs); it adds no normal package lines;
- adding `diagram-gantt,system-clock` renders the Gantt source as 8,707 bytes
  with `--runtime deterministic --fixed-today 2026-11-21` (SVG SHA-256
  `4dd8f588a960788cc2e296cc61a480ac2ba1ba2f89db6a9a819385be9341a8a0`);
  it adds no normal package lines.

Merman's `--suppress-errors` changes the failure contract: malformed input and
an unsupported feature returned exit 0 with an error SVG
(`aria-roledescription="error"`, 4,343 bytes for the malformed flowchart and
4,175 bytes for the class case), while an input-acquisition limit still returned
exit 1 with no stdout. A host that needs Mneme's "source plus concrete reason"
fallback must not treat a parse error SVG as success, or must parse its reason.
The runner therefore leaves `--suppress-errors` off.

The marker scan covers `<script>`, `javascript:`, event-handler attributes and
non-fragment external references. None of the 129 rendered outputs contained
those markers. This is a corpus check, not a general sanitizer audit. Merman's
default `parity` SVG for the accepted flowchart carries five `<foreignObject>`
labels and CSS/SMIL animation rules; its `resvg-safe` pipeline removed both in
the same cases (0 `foreignObject`, no active animation). Pele emitted neither
in this corpus.

## Admitted resources and host-side bounds

Mneme's parser remains the narrowest gate: 16,384 source bytes, 128 lines and
64 nodes, edges or sequence events, plus a 16-participant cap, an 80-byte node
label cap and an 80-byte edge-label cap. The engine profiles are much wider.

Merman `constrained()` declares 1 MiB source, 16,000 model items, 1 MiB model
text, nesting depth 128, 125,000 layout-work units, 12 MiB SVG, 125,000 SVG
elements and 12 MiB prepared/geometry data. The only Mneme bound that maps
directly is the source byte count:

| Probe | Merman constrained | Merman + `max_source_bytes=16384` |
| --- | --- | --- |
| exactly 16,384 B | rendered | rendered |
| 16,385 B | rendered (engine profile is 1 MiB) | refused: `... exceeding the 16384-byte limit (max_source_bytes)` |
| 50,001 B | rendered | refused at 16,384 B |
| exact 16 MiB | refused at its 1 MiB profile | refused at 16,384 B |
| 16 MiB + 1 | refused at its 1 MiB profile | refused at 16,384 B |

The item override does not reproduce Mneme's per-kind rules. A 64-item
aggregate ceiling rejected the **valid** 64-node/63-edge boundary
(`actual=127 maximum=64`) and rejected 65 nodes (`actual=129`) and 65 events
(`actual=67`). A 192-item ceiling accepted the valid boundary but also accepted
65 nodes and 65 events, because Merman counts entities and relationships
together. Neither the 64-item nor the 192-item setting is a substitute for
Mneme's 64-node/64-event/16-participant checks. Merman also accepted 129 lines,
17 participants and an 81-byte label under the source-only override; it has no
line or per-kind cap to map.

Pele's default public parser limit is 50,000 UTF-16 characters, with 5,000
edges and a 4,000,000-character output comparison; its bounded entry point adds
an independent 16 MiB UTF-8 source budget and returned SVG is separately capped
at 64 MiB. Measured:

| Probe | Pele default | Pele + `PELE_SOURCE_LIMIT=16384` |
| --- | --- | --- |
| exactly 16,384 B | rendered | rendered |
| 16,385 B | rendered | refused: `... longer than the limit of 16384 characters` |
| 50,001 B | refused: `... longer than the limit of 50000 characters` | refused at 16,384 |
| exact 16 MiB | refused at 50,000 | refused at 16,384 |
| 16 MiB + 1 | refused at 50,000 | refused at 16,384 |
| exact 16 MiB with Pele character limit disabled | **rendered** (1,479 B, 53–76 ms across two runs, 69,368 KiB maximum RSS) | n/a |
| 16 MiB + 1 with Pele character limit disabled | refused: `Native transport: declared input exceeds budget` | n/a |

Thus Pele's own byte ceiling is real but far above Mneme's; it must not be
trusted as the admission boundary. Pele also accepted 65 nodes, 65 events, 17
participants and an 81-byte label under the 16 KiB source override. Its
`MetricsResources` supplies deterministic fallback text metrics, but no clock:
Gantt failed until the harness supplied a fixed clock. That clock/calendar and
font resource contract is a host responsibility, not a drop-in default.

Peak RSS on admitted small cases was about 14.5–17.7 MiB for Merman and
8.6–9.9 MiB for Pele; the exact 16 MiB Pele case reached about 68.6 MiB. All
runs stayed under the 1 GiB address-space limit and the 5 s cutoff. The 1 ms
cutoff probe killed both backends (exit 137), so the process boundary is
functional and is not replaced by the engine's source cap.

## Format, dependency and license facts

Merman's minimal measured build exposes only `flowchart`, `sequence` and SVG
(`capabilities --json`). The full upstream source default is much larger and
selects `layout-elk`; the experiment deliberately built without it.

| Build | Normal dependency package lines | Binary bytes | License boundary |
| --- | ---: | ---: | --- |
| Merman minimal (`svg,diagram-flowchart,diagram-sequence`) | 141 | 23,495,384 | MIT OR Apache-2.0; no ELK crate |
| Merman + `layout-elk` | 143 | 26,376,752 | adds `merman-elk-layered`, EPL-2.0 |
| Merman + `diagram-class` | 141 | 25,214,744 | MIT OR Apache-2.0; no ELK |
| Merman + `diagram-gantt,system-clock` | 141 | 24,080,880 | MIT OR Apache-2.0; no ELK |
| Pele harness | 45 | 10,884,408 | MIT; crate is `#![forbid(unsafe_code)]` |

These are `cargo tree -e normal --prefix none` deduplicated package lines, not a
claim about every target or build dependency. The ELK port is
`merman-elk-layered`, declared EPL-2.0. Merman's own code is MIT OR Apache-2.0.
The ELK build changed flowchart SVG bytes while sequence bytes were identical:
the accepted flowchart hash moved from
`cff225881624f9ae58905fda5825dc2bd8e526380c55209f826f2c974ded30d8`
to `1b17d15d22acf599f81894317b551c20c0dc50745bfb0176ee5d3f697898f04a`;
the accepted sequence hash stayed
`70987a56653aa8e38734b58e970fe14a141423f4b7bf506655681a016ddb92f4`.
So a non-ELK feature-minimal build is a working deterministic renderer, but it
is not Mermaid 12.3's default ELK layout. If layout parity is required, the EPL
question is unavoidable.

Pele is the smaller license and dependency surface: MIT, `regex`, `url`,
`serde`/`serde_json` and `ryu-js` in the measured graph, all families behind one
engine, no browser and no JavaScript execution. It is also unreleased
(`0.3.0` from GitHub, not crates.io), its release/performance gate is open, and
its 16 MiB source cap is not a Mneme bound. A git/path pin therefore needs a
supply-chain and license review that the Merman dual-license path does not
avoid, just changes.

## Which writer could consume which output

The current export contract is explicit. HTML renders a `Block::Diagram` with
`render_source` as `<pre class="diagram">source</pre>`; PDF writes the same
source as text because its writer is a bounded text-only PDF 1.4 subset with
WinAnsi fonts and an 8 MiB/line budget. The Iced preview draws a
`diagram::Drawing` on a canvas; it has no SVG consumer.

- **HTML export** is the only plausible first consumer. It could inline a
  sanitized, self-contained SVG string for an admitted diagram and keep the
  current source-plus-reason fallback. Merman `resvg-safe` is the better
  candidate than default `parity`: it removed `<foreignObject>` and active
  animation in the measured cases. The writer would still need to reject
  scripts, event attributes, external resources and unsafe links, choose
  distinct SVG IDs/prefixes for multiple diagrams, and validate the final
  string. Pele SVG also qualifies in this corpus, but adds the unreleased
  dependency and host font/clock contract.
- **PDF export** cannot consume either engine's SVG under the current writer.
  It has no SVG parser, no vector-path emission and no raster embedding except
  the documented omission notice. Merman can emit its own complete PDF, but that
  is a second document and not a page inserted into the existing PDF 1.4 writer;
  Pele emits only SVG. PDF remains source-text fallback unless a separate
  OpenSpec writer change chooses a vector/raster path.
- **Iced preview** cannot consume SVG directly. Merman PNG/JPEG or a raster
  pipeline would add a new image path and font/resource budget; the current
  canvas remains the bounded default for flowchart and sequence. The local
  parser also provides the reason strings the spec requires.
- **Android** was not reviewed. The issue's note that formulas and diagrams are
  not drawn on the companion is not a renderer decision this experiment can
  settle.

## Decision

**NO ADOPTION.** Neither engine meets all of the existing `rich-rendering` and
`export-publish` contracts without host work:

- Mneme's 16 KiB/128-line/64-item admission and fallback must stay in front of
  either engine. Merman's constrained profile, Merman item overrides and Pele's
  16 MiB cap all admit input Mneme refuses, and Merman cannot express the line,
  participant or label limits in one aggregate item cap.
- Merman's bounded, deterministic non-ELK SVG is technically promising for HTML,
  but the non-ELK layout differs from Mermaid 12.3 ELK output; ELK is EPL-2.0.
  Its `--suppress-errors` mode also violates the "visible source plus reason"
  contract unless the host detects the error SVG.
- Pele is MIT and smaller, but is unreleased, requires a git pin and a host
  clock/font contract, and its public cap is far wider than Mneme's.
- No writer change is safe before an OpenSpec change to `rich-rendering` and
  `export-publish`, with tests for fallback reason preservation, SVG
  sanitization, multiple-diagram IDs, deterministic output and the exact
  admission limits. PDF and the Iced canvas stay out of the first step.

## Exact commands

Prepare the pinned checkouts and both native paths (no upstream script is run):

```sh
node experiments/mermaid/prepare-backends.mjs --root /tmp/mneme-mermaid-eval
```

Run the full comparison and the process-cutoff probe:

```sh
node experiments/mermaid/run.mjs \
  --merman-bin /tmp/mneme-mermaid-eval/bin/merman-cli \
  --pele-bin /tmp/mneme-mermaid-eval/bin/pele-harness \
  --merman-src /tmp/mneme-mermaid-eval/merman \
  --pele-src /tmp/mneme-mermaid-eval/pele-rs \
  --out /tmp/mneme-mermaid-eval/mermaid-report.json \
  --repetitions 2 --cutoff-probe
```

Add `--save-svg DIR` to retain the first SVG for each rendered case/arm. The
runner fails with a non-zero status if any result is unstable, partial or
non-deterministic; expected refusals still produce a report and exit 0.

Build the ELK variant used for the layout comparison:

```sh
cd /tmp/mneme-mermaid-eval/merman
CARGO_TARGET_DIR=/tmp/mneme-mermaid-eval/target cargo build --release --locked \
  -p merman-cli --no-default-features \
  --features svg,diagram-flowchart,diagram-sequence,layout-elk
node experiments/mermaid/run.mjs \
  --merman-bin /tmp/mneme-mermaid-eval/target/release/merman-cli \
  --pele-bin /tmp/mneme-mermaid-eval/bin/pele-harness \
  --out /tmp/mneme-mermaid-eval/mermaid-report-elk.json
```

Replace `layout-elk` with `diagram-class` or
`diagram-gantt,system-clock` for the family probes; Gantt also needs
`--runtime deterministic --fixed-today 2026-11-21`.

Inspect the retained report without re-running anything:

```sh
jq -r '.results[] | [.case,.arm,.outcome,.deterministic,.runs[0].svgBytes,.runs[0].stderrFirstLine] | @tsv' \
  /tmp/mneme-mermaid-eval/mermaid-report.json
jq '.backends, .protocol.backendIsolation, .cutoffProbes' \
  /tmp/mneme-mermaid-eval/mermaid-report.json
```

The 1 ms cutoff probe is deliberately below the binary startup time; it is a
check that the outer timeout works, not a performance measurement. The report's
timings and RSS are host-specific and must not be compared across machines.

## What was not measured

- Full Mermaid family coverage, Merman's PNG/JPEG/PDF/ASCII outputs, its default
  all-diagram/ELK build, or its full crate graph.
- HTML or PDF integration, inline SVG sanitization in the real writer, multiple
  diagrams on one page, CSP behavior, or browser rendering of either SVG.
- Android, non-Latin/RTL/emoji-heavy labels, pathological Unicode, deeply nested
  ELK layouts, cancellation timing, or long-running memory growth.
- Pele's output comparison at 4,000,000 characters and 64 MiB, Merman's
  12 MiB SVG budget, or allocator-level peak memory. `%M` is GNU time's maximum
  resident set, not an exact allocation bound.
- A security audit of either sanitizer, or a proof that an admitted SVG is safe
  in every consumer. The marker scan is a corpus observation.

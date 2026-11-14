# Design: bounded model extraction for consolidation

## Authority and request contents

The existing workspace adapter selects exact retained source revisions from one pinned scope, base revision and eligibility generation. The model receives only source text, a byte-base offset, and opaque entity handles plus generic host-selected labels. Mneme record ids, gold labels, hidden observations, tools, acceptance decisions and executable configuration are not supplied. Source text is data, not worker authority.

The shared `mneme-recall::inference` seam accepts a validated `InvocationConfig` and `InvocationLimits`. Configuration binds model and tokenizer identities/digests, prompt/template, schema and decoding settings, plus adapter version. The host supplies an absolute worker executable and fixed argv; no shell interpolation or inherited environment is used. Input is exact bounded JSON on stdin. Output is byte-capped before parsing, and the worker process group is terminated and reaped on timeout/cancellation before the invocation returns. There are no automatic retries.

`ModelExtractor` sends an OpenAI-compatible chat-completions request as-is and parses `choices[0].message.content` as a strict versioned claim envelope. A configured curl worker may translate that stdin/stdout contract to a pinned `/v1/chat/completions` endpoint, but the Mneme runner neither embeds credentials nor creates another scheduler. Model-reported identity must match the configured model; server-provided usage is retained when valid and otherwise marked unavailable.

## Proposals and provenance

Each model claim refers to an opaque host-issued entity handle and a span relative to the exact visible source text. The host resolves the handle to a scoped record, verifies the quote byte-for-byte, and converts the relative span to the source's absolute byte coordinates. Invalid handles, malformed schemas, fabricated offsets, quote mismatches, or output beyond the cap produce no proposal. A generated assertion is attributed as model extraction and records input/configuration digests, reported model, measured elapsed time, and usage. Correct citations do not establish semantic support: unsupported interpretations remain pending hypotheses for the existing explicit review and acceptance path.

Deterministic summaries use the existing default path and are never marked as model output. A job declaring an extractor but lacking the matching supervised model configuration reports `ModelUnavailable`; it does not silently fall back to deterministic output. A policy/model/configuration change is a distinct retry identity.

## Durable budget and recovery

Before dispatch, the runner persists a reservation for one input's exact serialized bytes, configured output cap, and wall-time cap. Per-job call, cumulative input/output-byte, and observed elapsed budgets are finite and independently bounded. Declared deterministic work remains `declared_work_ms`; host-measured monotonic time is `observed_elapsed_ns`. Unknown token usage is an explicit unavailable telemetry value, never zero. Each input has one durable attempt; uncertain/interrupted calls are not automatically retried, preventing budget reset or duplicate work.

Progress contains only digests, byte counts, timestamps/durations, status, usage, identities, and proposal ids—no source-bearing prompt or response. The durable progress snapshot is an existing registered path supplied by the host; it is not an unregistered model cache. Model responses that become normal workspace proposals are written only through the existing workspace commit and retention paths.

On resume, the adapter first reconciles already committed proposal ids and the same job identity. A reserved or invoked-but-uncommitted attempt remains unresolved and is not replayed. Current base, scope, eligibility generation and every source's exact revision/availability are checked before inference and again before commit. Forget/access changes, cancellation, timeout, stale base or changed inputs suppress the candidate and prohibit a late write. Compare-and-swap remains the final authority.

## Evaluation boundary

Contract tests using synthetic JSON workers are fixtures, not evidence of model execution or usefulness. Actual model invocation and held-out comparison require a host-pinned runtime/configuration and the #14/#10 evaluator contracts. No default change is authorized without an independently scored comparison against no consolidation and deterministic consolidation, with retrieval/review policy fixed and all latency, usage, uncertainty, citation and downstream effects reported.

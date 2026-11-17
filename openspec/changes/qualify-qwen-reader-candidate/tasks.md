## 1. Pin a device-free candidate

- [x] 1.1 Bind exact Qwen artifact, embedded tokenizer, loaded chat-template metadata, pinned runtime/server/worker argv, role schemas/settings, historical reader control, thinking/history rules, and finite limits in a versioned profile.
- [x] 1.2 Refuse profile drift and unsupported reasoning/output controls; retain an `INCONCLUSIVE` report with historical controls, blocked live arm, limitations and no-fresh-held-out state.

## 2. Preserve parser, citation and privacy contracts

- [x] 2.1 Exercise malformed, oversized and truncated outputs; invalid handles, optional uncertainty bounds, invalid UTF-8 spans, out-of-range spans and unsupported reader citations through existing adapters/validators.
- [x] 2.2 Prove omitted uncertainty remains valid, valid proposals remain pending, and private expected-label changes do not affect model-visible request bytes/digests.

## 3. Integrate and verify

- [x] 3.1 Add an explicit device-free qualification CLI and retain the generated report and benchmark limitations.
- [x] 3.2 Run app, acceptance, OpenSpec, Octet and document checks; do not run a live model because the owner did not authorize one.

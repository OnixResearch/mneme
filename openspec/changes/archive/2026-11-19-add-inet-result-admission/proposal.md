# Why

Lattice's opt-in pure interaction-net worker profile ([Lattice #14](https://github.com/OnixResearch/lattice/issues/14), change `qualify-pure-inet-worker-profile`, requirement `r[lattice.pure_inet_profile.ownership]`) evaluates one two-input wrapping-I64 program on the pinned Noble net (`2677ec88ddb1600d42bbea8d14409c45e39edc95`) and publishes a `lattice.pure-inet-result.v1` document. The document echoes an opaque `consumer_binding` that Lattice never interprets: Mneme owns canonical storage, authorization and erasure, and must refuse a result whose snapshot, schema, authorization or erasure binding has been superseded, even when the worker reports complete reduction. The last open Lattice #14 criterion is exactly this consumer check, and the archived `add-optional-inet-compute` experiment deliberately built no release-time recheck.

# What Changes

- Add `mneme_eval::inet::consumer`: a pure admission decision and a thin workspace shell.
- Bind a request to the authorized snapshot (workspace genesis and committed revision), the feature and result schemas, the principal and exact scope set, and the eligibility (erasure) generation, together with the exact program, inputs and producer identities. The record's BLAKE3 identity is the `consumer_binding` Mneme sends to Lattice.
- Extract the frozen score's two features from the authorized snapshot only, and author the exact Lattice program and input artifacts and invocation arguments.
- Admit a returned document only when the record verifies, the document is an authoritative complete result for that binding and computation, the result is a canonical decimal I64 equal to the independent `i128` oracle, and every binding is still current; otherwise refuse with a typed reason that names each superseded binding.
- Synthetic fixtures accept a valid bound result and then reject it after each supersession, over a real scratch workspace and a real retention forget.

# Capabilities

## New Capabilities

- `inet-result-admission`: optional consumer admission of Lattice pure-net results against Mneme's current snapshot, schema, authorization and erasure bindings.

## Modified Capabilities

None. `inet-compute`'s NO-GO stands: no backend is enabled, and no recall, ranking or memory operation calls this module.

# Impact

Application crate `mneme-eval` only, with a direct `blake3` dependency already present in the lock. The private engine and its pin are unchanged. The change is registered in [the optional inventory](../../../../docs/experiments.json) and stays outside required completion.

# Dependencies

- `add-optional-inet-compute`: the frozen score program, feature domain and `i128` oracle.
- `add-canonical-workspace`: committed revisions, genesis identity and the eligibility generation.
- `add-retention-and-retraction`: forget advances the erasure barrier the binding records.
- `add-agent-memory-api`: the principal and authorized scope set of a local session.
- Lattice `661499d282c2e79ebefbd0f9b35beb5f8d7795cd`, `docs/pure-inet-worker-profile.md` and `lattice.pure-inet-result.v1`; Noble `2677ec88ddb1600d42bbea8d14409c45e39edc95` with `ngraph-net-i64/3` and `noble-net-i64-rules/3`.
- No Mneme capability depends on this change.

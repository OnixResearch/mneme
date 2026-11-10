# 1. Domain schema

- [x] 1.1 Assess existing memory-ir contracts and relevant schema/content-identity cores under [docs/reuse.md](../../../../docs/reuse.md); verify the assessment records compatible concepts, semantic gaps, licensing boundaries, and an explicit reuse-or-separate decision without assuming compatibility.
- [x] 1.2 Define version 1 record envelopes and core record-kind declarations; verify valid fixtures parse and unknown versions/kinds produce field-addressed errors.
- [x] 1.3 Implement opaque record/revision IDs and explicit references; verify rename/equal-content cases retain distinct identities and invalid local reference kinds are rejected.
- [x] 1.4 Define scope and valid/recorded-time primitives; verify unknown, open-ended, future-effective, and invalid interval fixtures remain distinguishable.

# 2. Encoding and validation

- [x] 2.1 Implement canonical Preserves encoding with versioned digest metadata and explicit value boundaries; verify same-envelope collection permutations canonicalize equally, identity/provenance changes alter full-record fixture digests, and payload equality never merges IDs.
- [x] 2.2 Implement the versioned tagged JSON codec; verify bidirectional fixtures for symbols, strings, large integers, exact floats, bytes, sets, records, and non-string dictionary keys.
- [x] 2.3 Enforce authoritative-field and embedded-value rules; verify dropped annotations never change authorization/lifecycle and live embedded objects are refused for durable records.
- [x] 2.4 Add adapter capability checks and structured conversion errors; verify unsupported numeric ranges and value kinds fail without lossy fallback or partial payload changes.

# 3. Evolution contract

- [x] 3.1 Implement compatibility handling for retained extension fields; verify an older supported editor roundtrips declared extensions or refuses the edit without overwriting them.
- [x] 3.2 Add versioned migration planning and execution over record revisions; verify a failing migration leaves its source intact and a successful migration records its lineage.
- [x] 3.3 Publish shared codec/domain fixtures for dependent capabilities; verify fixtures separate stored proposed assertions from epistemically accepted assertions and use no fabricated runtime modules.

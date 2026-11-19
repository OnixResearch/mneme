# Tasks

The capability is a consumer check for Lattice's opt-in pure-net profile. It enables no backend; scheduling, caching, replay and artifact retention are not built.

## 1. Bind

- [x] 1.1 Register `add-inet-result-admission` only in `docs/experiments.json` with optional completion scope; required plan, owners and gates are unchanged.
- [x] 1.2 Define the versioned binding record (snapshot, schema, authorization, erasure, computation) and its BLAKE3 key-derived consumer binding; a checked-in record's identity matches an independent `b3sum --derive-key` derivation.
- [x] 1.3 Prepare a request from one pinned workspace snapshot and an authorization, extracting features only from authorized scopes and refusing out-of-domain features; author the exact program and input artifacts and Lattice invocation arguments.

## 2. Admit

- [x] 2.1 Read a `lattice.pure-inet-result.v1` document strictly: schema, complete and authoritative, consumer binding, program, inputs, producer, net contract, rule table and canonical decimal result; tests cover diagnostics, missing fields, crossed fields, JSON numbers and non-canonical integers.
- [x] 2.2 Check the result against the independent `i128` oracle before comparing bindings, and refuse corrupt or unsupported records.
- [x] 2.3 Compare recorded and current bindings, refusing a foreign workspace and naming every superseded binding in order; an unreadable state admits nothing.

## 3. Verify

- [x] 3.1 On a real scratch workspace, admit a valid bound result and then refuse it after a new commit (snapshot), a successor feature schema (schema), a narrowed and a widened scope set (authorization), an eligibility barrier (erasure) and a retention forget (snapshot and erasure).
- [x] 3.2 Run the locked workspace tests, formatting, Clippy and the planning checks, and record the consumer contract and its non-claims in `docs/inets.md`.

## 1. Scenario model and runner

- [x] 1.1 Add the versioned bounded branching scenario schema and separate
      visible inputs from hidden oracle expectations.
- [x] 1.2 Add isolated rooted-tree execution, deterministic replay, fresh
      attempt identities, fixed-transcript and closed-loop labels, and a
      standalone report-returning runner.
- [x] 1.3 Preserve existing continuation fixture and runner behavior.

## 2. Production-backed memory and coding scenarios

- [x] 2.1 Exercise correction, support, pruning, forgetting, restart,
      old-revision recall, and scope-denied API reads with observed results.
- [x] 2.2 Exercise fail, panic, cancellation, timeout, sibling isolation, lost
      action observation, and read-only resume postconditions.
- [x] 2.3 Run the bounded local coding verifier red then green and reject stale
      evidence after candidate or requirement changes.

## 3. Draft session custody and integration

- [x] 3.1 Create actual session/version draft artifacts through production
      controller APIs and test exact explicit recovery binding.
- [x] 3.2 Use registered retention participants, inject a late artifact after
      planning, independently enumerate it, resume cleanup, and verify physical
      absence.
- [x] 3.3 Add the fixture and focused acceptance assertions; parent wires the
      fixture manifest, required-capability registry, CLI command, and runs all
      build/test/lint gates.

## 4. Public contract

- [x] 4.1 Document the branching fixture and report schema in
      `docs/evaluation-schema.md`, distinguishing contract fixtures from model
      performance and fixed-transcript from closed-loop evaluation.

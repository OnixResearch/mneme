## 1. Local editing slice

- [ ] 1.1 Integrate the pinned brittonr/rats Ratcore and native iced-widgets libraries with one compatible Iced source/revision family; verify a real Rust/Nix consumer source/preview prototype uses no default network service or direct database writes.
- [ ] 1.2 Implement recoverable source drafts, revision labels, sanitized preview, and diagnostics; verify failed validation and application restart preserve an unsaved draft without changing committed queries.
- [ ] 1.3 Implement typed entity property controls and explicit binding edits; verify property-only changes preserve source bytes and unsupported types are never silently coerced.
- [ ] 1.4 Implement commit intents with persistent idempotency keys and conflict presentation; verify retries commit once, post-commit publication failure retains the accepted revision, and concurrent external edits remain recoverable.

- [ ] 1.5 Implement the Mneme snapshot-to-Rats projection and typed-intent adapter; verify canonical and component IDs remain distinct and stale revision or changed authorization/erasure generation is revalidated before any command or effect.

## 2. Revisioned browsing and evidence

- [ ] 2.1 Implement shared revision/scope/version state and current authorization/erasure invalidation; verify historical cached previews, rows, and snippets cannot reveal newly suppressed content.
- [ ] 2.2 Implement bounded table filtering, sorting, and paging with explicit editable-cell mappings; verify computed cells are read-only and loaded-page ordering is not labeled global.
- [ ] 2.3 Implement bounded graph navigation with stable IDs, edge provenance, and coverage labels; verify omitted edges do not appear as negative facts and selecting an edge opens its explanation.
- [ ] 2.4 Implement claim/evidence inspectors with valid-time and recorded-time views; verify exact spans, ancestry deduplication, scoped expansion, and distinct raw-pruning, retraction, and explicit-forget states.

## 3. Agent work and interaction quality

- [ ] 3.1 Implement proposal inspection and explicit accept/reject commands; verify merely opening a proposal has no mutation effect and stale proposals produce actionable conflicts.
- [ ] 3.2 Implement checkpoint/resume views separating planned, attempted, observed, and verified states; verify resuming an uncertain external action never executes it.
- [ ] 3.3 Implement execution/coverage feedback, cancellation, and stale-response suppression; verify timeouts and partial results remain visible and a late response cannot replace a newer query.
- [ ] 3.4 Verify keyboard navigation, focus return from evidence, meaningful control labels, and non-color status cues across editor, properties, table, graph, and proposal flows.

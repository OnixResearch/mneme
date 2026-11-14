# Tasks

- [x] 1.1 Define the bounded v1 transport and canonical signed-byte profile; pin the established signature dependency and document its license.
- [x] 1.2 Implement strict parsing, host-key signature verification, source/evidence/assertion digest checks, and distinct authentication outcomes.
- [x] 1.3 Implement host-policy admission for issuer/key epoch, revocation, audience, scope, trusted time, policy generation, subject mapping, and initial-only revision handling.
- [x] 1.4 Build deterministic source/evidence/proposed-assertion records and commit them through `Memory::commit_at_base`; reject equivocation, stale policy/base, and current forget barriers.
- [x] 1.5 Add positive, tampering, spoofed-key, malformed/oversized, replay/conflict, false-claim-proposed, and precommit-barrier regressions.
- [x] 1.6 Add a bounded local CLI import/synthetic-sign smoke module for parent wiring; retain no private key or imported source text in diagnostics.
- [x] 1.7 Run the affected engine Rust, pinned Nix, OpenSpec, and consumer checks; record exact commands, results, dependency revision/license, and non-claims.

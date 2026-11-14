# Add authenticated assertion imports

## Why

Mneme can retain attributed assertions and exact source revisions, but it has no
bounded intake path for an externally signed assertion. A signature must
authenticate bytes and provenance without becoming a truth judgment, local
authorization, or permission to execute imported policy.

## What Changes

- Add one opt-in local-file profile for a trusted issuer's source and one
  attributed assertion over an exact source-byte span.
- Verify a versioned, domain-separated canonical Preserves message using a
  host-supplied issuer/key policy; never trust an embedded public key.
- Map foreign revision identity deterministically to local source, evidence,
  and proposed-assertion records, then commit through the existing memory and
  workspace coordinator path.
- Keep signature verification, current issuer/scope/time eligibility, ordinary
  memory validation, replay/equivocation, and retention barriers distinct.
- Exclude decisions, procedures, rules, derivations, permissions, receipts,
  key-policy updates, network transport, and automatic trust onboarding.

## Capabilities

### New Capabilities

- `authenticated-import`: bounded local intake of an authenticated source and
  proposed assertion.

### Modified Capabilities

None. Existing evidence-memory and memory-retention requirements remain
authoritative for imported records.

## Impact

Prerequisites: `add-canonical-workspace`, `add-evidence-memory`,
`add-retention-and-retraction`, `add-agent-memory-api`, and
`extract-headless-engine`.
This opt-in extension is admitted to the current completion plan. It adds no
distributed synchronization, private retrieval, or truth-inference capability.

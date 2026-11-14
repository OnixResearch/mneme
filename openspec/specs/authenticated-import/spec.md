# authenticated-import Specification

## Purpose
How a host imports one externally signed source and attributed assertion: signature verification over canonical bytes, host-policy admission, deterministic proposed records, idempotent replay and retention barriers, without treating a signature as truth or acceptance.

## Requirements

### Requirement: Authenticated bundles have one bounded canonical profile

The local importer SHALL accept only the versioned source-plus-assertion profile, verify exact source, evidence, and assertion digests, and authenticate canonical domain-separated Preserves bytes with an established signature implementation and host-supplied key.

#### Scenario: Trusted issuer authenticates one source and assertion

- **WHEN** a bounded v1 bundle has canonical fields, matching raw-source, evidence, and assertion digests, and a valid strict Ed25519 signature from the configured issuer key
- **THEN** the importer returns an opaque authenticated bundle for separate host-policy admission

#### Scenario: Input is malformed, oversized, ambiguous, or uses an unknown profile

- **WHEN** a bundle exceeds the byte bound, is truncated, has duplicate/unknown fields, uses a noncanonical encoding, or names an unsupported algorithm/profile
- **THEN** the importer refuses it before producing an import plan or changing workspace state

#### Scenario: Content or signed provenance is altered

- **WHEN** source bytes, assertion bytes, issuer/key identity, external revision, audience, scope, validity, or sequence are changed without a matching trusted signature
- **THEN** authentication fails and no record is committed

### Requirement: Authentication is distinct from current admission

The importer SHALL evaluate issuer eligibility, key epoch/revocation, audience, scope, freshness, subject mapping, and policy generation using host-supplied policy and trusted time, never bundle-supplied keys or grants.

#### Scenario: Valid signature is revoked, expired, or outside host scope

- **WHEN** the signature is valid but the current host policy revokes the issuer/key, rejects its key epoch, audience, or scope, or the trusted time falls outside the signed validity interval
- **THEN** the importer reports a nonadmissible eligibility outcome distinct from invalid cryptography and creates no plan

#### Scenario: Bundle carries a self-asserted public key

- **WHEN** a bundle is signed by a key embedded with or claimed by that bundle but not by the configured host policy key
- **THEN** the claimed key does not authenticate the bundle

#### Scenario: Foreign subject has no host mapping

- **WHEN** the authenticated assertion names a foreign subject that the host has not mapped to an existing local entity
- **THEN** admission is refused without creating a local entity or trusting a bundle-supplied local id

### Requirement: Admitted assertions remain proposed and evidence-linked

An admitted bundle SHALL create one local source revision with exact source bytes, one pinned evidence record, and one assertion with `import` origin and `proposed` lifecycle through the normal memory batch validator.

#### Scenario: Signed false claim is imported

- **WHEN** an otherwise admissible issuer signs a false assertion over exact source bytes
- **THEN** the local assertion remains proposed, has its source span and issuer attribution, and has no acceptance decision or independent-truth status

#### Scenario: Imported bundle attempts to carry executable policy or promotion

- **WHEN** input includes a decision, accepted lifecycle, rule, procedure, derivation, permission, receipt, or key-policy update
- **THEN** the fixed profile rejects the extra content; no imported instruction executes or promotes a claim

### Requirement: Foreign identity, replay, and equivocation are explicit

The importer SHALL map `(issuer, external record, external revision)` deterministically to new local provenance and proposed-record ids, preserve the external mapping, and never overwrite unrelated local records.

#### Scenario: Exact external revision is imported repeatedly or re-signed

- **WHEN** identical external revision content is replayed or re-signed under an eligible key epoch
- **THEN** the importer returns an idempotent result without adding a source or independent support root

#### Scenario: Same external revision carries different content

- **WHEN** the same issuer and external revision identity is presented with different authenticated source or assertion content
- **THEN** the importer reports an equivocation/conflict and leaves committed records unchanged

#### Scenario: Unsupported predecessor or sequence is presented

- **WHEN** the bundle names a predecessor or a sequence other than the profile's initial revision
- **THEN** admission refuses the incomplete external revision chain rather than treating the item as latest or complete

### Requirement: Commit revalidates local transactional and retention authority

An import plan SHALL bind exact bytes, local identity mapping, actor, target scope, expected base, host policy generation, and current retention generation; commit SHALL revalidate these before writing.

#### Scenario: Base or policy changes after planning

- **WHEN** another command changes the workspace base or host issuer policy after plan creation
- **THEN** the import is refused as stale/conflicting and does not bypass coordinator CAS or policy checks

#### Scenario: Forget barrier advances before import or replay

- **WHEN** the plan was prepared before a current forget barrier or its mapped source/assertion is suppressed
- **THEN** commit refuses before coordinator idempotency replay can expose old content, and no imported bytes or records become eligible again

#### Scenario: Normal committed import is retried without an eligibility change

- **WHEN** the same admitted request is retried under the unchanged policy and retention generation
- **THEN** the result is idempotent and the coordinator's existing request identity rules remain authoritative

### Requirement: Signed items do not establish completeness or truth

An authenticated import SHALL establish only that the trusted issuer signed the included item and exact source digest; it SHALL NOT establish truth, external database completeness, global freshness, or absence of unlisted records.

#### Scenario: No matching assertion appears in the bundle

- **WHEN** a bundle omits an assertion or source not included in its signed profile
- **THEN** successful import cannot be used as evidence that the omitted assertion is false or absent

### Requirement: Issuer policy changes do not rewrite committed history

Issuer revocation or a policy-generation change SHALL block new admissions and stale uncommitted plans without rewriting prior proposed assertions or treating them as false; committed records remain subject to the ordinary memory lifecycle and retention/forget rules.

#### Scenario: Issuer key is revoked after a successful import

- **WHEN** a host revokes the issuer key after an assertion has been committed
- **THEN** future imports and stale plans are refused, while the existing assertion remains proposed history and can only change through ordinary local lifecycle or retention actions

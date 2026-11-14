# Design: authenticated assertion imports

## Authority and wire profile

The engine exposes a `mneme-authenticated-import-v1` tagged Preserves document
through Mneme's existing strict tagged-JSON transport. Input bytes are capped
before decoding; the core decoder rejects malformed or noncanonical Preserves
values, excess nesting, trailing data, and ambiguous JSON field spellings. The
fixed profile admits exactly one source byte string and one assertion value.
It rejects unknown fields and unsupported algorithms rather than guessing.

The signed record binds the encoding and signature profile, issuer, key id and
epoch, foreign record/revision identity, intended audience and scope, sequence
and predecessor, validity interval, source digest, evidence digest, and
assertion digest. The evidence digest commits to the source digest, exact span,
support/challenge relation, fixed import origin, and empty ancestry; the
assertion digest commits to the canonical typed assertion. The
signature message is the domain separator
`mneme.authenticated-import.v1\0` followed by the canonical Preserves binary
encoding of that record. Source bytes are independently hashed as exact raw
bytes; assertion values are hashed using Mneme's canonical payload digest.
The importer uses `ed25519-dalek` `=2.2.0` (BSD-3-Clause) with strict Ed25519
verification; no cryptographic primitive is implemented locally. Its SHA-256
framing uses the existing workspace `sha2` `0.10.9` pin (MIT OR Apache-2.0).
The content-addressed key id is derived from the host-supplied public key,
while the bundle carries only the id and epoch.

## Trust and admission

Authentication verifies the signature with a host-provided `ImportPolicy`; no
key bytes from the bundle enter key lookup. A valid signature produces an
authenticated value, not an admitted command. Admission separately checks the
current issuer/key epoch and revocation state, exact audience and scope, host
policy allowlists and generation, an explicit host mapping from the signed
foreign subject to an existing local entity, the host-supplied trusted time,
and the profile's supported initial revision (`sequence = 1`, no predecessor).
Validity is inclusive at `not-before` and exclusive at `expires-at`. Unknown
trust keys, invalid signatures, revoked keys, stale policy, expired items, and
scope/audience failures have distinct outcomes.

No bundle-supplied local record/workspace ids, transaction time, lifecycle,
decision, permission, rule, procedure, or completion result is accepted. A
signed false claim remains a proposed assertion. An evidence record pins the
exact source revision and byte span; both evidence and assertion use the
`import` origin, with the issuer attributed as author.

## Mapping and transaction

The local `evidence` and `assertion` record/revision ids are derived from
versioned hash domains over `(issuer, external record, external revision,
scope, record kind)`. The local `source` and revision ids are derived from
`(scope, exact source digest)` so byte-identical artifacts share a support root.
The map is independent of signature key rotation, so a re-sign does not create
a second support root. Existing ids are compared against the expected records:
identical imports are idempotent; a same-identity mismatch is an
equivocation/collision refusal. The evidence extension retains issuer/key/epoch,
foreign record/revision/subject identity, signed timing/audience/scope, host
policy generation, a digest of the canonical signed bytes, and the signature,
without retaining a second
copy of the assertion value or adding a receipt record. This metadata therefore
does not become a path around record/source forgetting. The
mapping, actor, target scope, exact source bytes, expected workspace base,
retention eligibility generation, policy generation, and deterministic
idempotency key are bound in the plan.
The local CLI rereads its bounded host-policy file and refreshes trusted time
immediately before commit, then passes those current values back to the API.

The only write is a normal `Memory::commit_at_base` batch containing the exact
source revision/blob when not already retained, one evidence record, and one
proposed assertion. The coordinator still owns CAS, idempotency, immutable
source blobs, and current retention validation. The
import shell holds the store's eligibility guard across current snapshot,
suppression, duplicate checks, coordinator commit, and result validation. A
retention barrier therefore either advances first and refuses the stale plan,
or waits for the import commit and inventories its records. A generation
recheck before releasing any commit result prevents a stale pre-forget
coordinator replay from being reported as a successful import. A successful
import does not prove completeness or latestness of the issuer's database and
cannot support closed-world negation.

Issuer revocation or a policy-generation change blocks new admission and makes
an uncommitted plan stale; it does not rewrite or declare false an already
committed proposed assertion. Historical records remain subject to ordinary
memory lifecycle and retention/forget rules. This first profile does not add a
dynamic issuer-policy lookup to belief views or claim that a signature is
truth.

## Alternatives rejected

- Embedding a self-attested public key would let an attacker authenticate its
  own statement; host policy owns all key material and trust decisions.
- Signing JSON text would make whitespace and key-order differences alter the
  signature; the fixed typed record is encoded canonically as Preserves.
- Importing a decision, accepting the assertion, adding a local receipt, or
  interpreting signed instructions would cross the existing policy boundary.
- Storing foreign ids as local record ids would permit collisions or overwrite
  unrelated state; local ids are deterministically derived and coordinator
  validation remains authoritative.
- Network synchronization, rule import, private retrieval, and key onboarding
  are outside this first profile.

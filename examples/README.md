# Synthetic examples

These files illustrate the source/record boundary. They contain invented project
data and do not represent an implemented schema, ingestion result or benchmark.

- [project.adoc](project.adoc) is editable prose with an entity binding and a
  stable section anchor.
- [memory.pr](memory.pr) is one Preserves sequence containing illustrative typed
  records. Its version `0` is an example marker, not a supported Mneme schema.

The intended flow is to retain the exact source bytes in a committed source
revision, bind its entity, then create an explicitly attributed proposed
assertion. The example source-revision ID names that hypothetical snapshot; a
real importer must compute and verify its content identity and source locator.
The sample does not invent a verified hash or pretend that import has happened.

The assertion's world-valid time is unknown. Its example recording time is
separate. It is proposed, even though the original author states the sentence
directly. An acceptance policy may subsequently promote it with an attributed
decision. A citation always resolves against the recorded source revision rather
than the latest file at the same path.

When that section changes, the old assertion and its exact source revision remain
historical unless retention policy removes them. A new assertion can supersede
the old one. Explicit forgetting suppresses the source and dependent semantic
copies, including historical reads; deleting a search-index entry alone is
insufficient.

The record spellings here are illustrative and remain unsupported by any parser.
The implemented `typed-records` schema is version 1 and is documented, with its
tagged JSON spelling, in
[implementation decisions](../docs/implementation-decisions.md#typed-record-profile-decisions).
Round-trip and rejection fixtures live under `fixtures/evaluation/`. This
Preserves-text example is not loaded by the evaluation harness.

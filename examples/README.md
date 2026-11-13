# Synthetic examples

These files illustrate the source/record boundary. They contain invented project
data and do not represent a benchmark. The AsciiDoc and entity examples are
importable under the current rules; `memory.pr` is not.

- [project.adoc](project.adoc) is editable prose with a literal `:entity-id:`
  header binding and two stable section anchors. The identifier is the required
  form: sixteen bytes rendered as 32 lowercase hexadecimal digits.
- [entity.json](entity.json) is one tagged `mneme-record` entity record with that
  same record ID, in scope `project:cedar`. It is the record the header binding
  must resolve to before the document can be imported.
- [workspace-command.json](workspace-command.json) is a `mneme.workspace-command`
  template carrying that entity as its only record. `baseRevision` is a
  placeholder on purpose: copy the revision printed by
  `mneme workspace status <root>` into it, then commit it with
  `mneme workspace commit <root> workspace-command.json`. The command format and
  the tagged values are documented in
  [implementation decisions](../docs/implementation-decisions.md#typed-record-profile-decisions).
- [memory.pr](memory.pr) is one Preserves sequence containing illustrative typed
  records. Its version `0` is an example marker, not a supported Mneme schema,
  and no reader parses it.

The intended flow is to commit the entity, retain the exact source bytes in a
committed source revision, and bind the document to its entity. A proposed
assertion about the source is then explicitly attributed rather than implied by
the document. The example source-revision ID in `memory.pr` names a hypothetical
snapshot; a real importer computes and verifies the content identity itself.

The illustrative assertion's world-valid time is unknown, and its example
recording time is separate. It is proposed, even though the original author
states the sentence directly. An acceptance decision may later promote it with
attribution. A citation always resolves against the recorded source revision
rather than the latest file at the same path.

When a cited section changes, the old assertion and its exact source revision
remain historical unless retention policy removes them; a new assertion can
supersede the old one. Explicit forgetting suppresses the source and dependent
semantic copies, including historical reads, and a completed forget also removes
registered participant copies such as the desktop's persisted drafts. Deleting a
search-index entry alone is insufficient.

Round-trip and rejection fixtures live under `fixtures/evaluation/`. The
Preserves-text example here is not loaded by the evaluation harness.

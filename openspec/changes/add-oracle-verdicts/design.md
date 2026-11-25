# Design

## Decisions

- **Convention over schema.** Entities carry the nouns (`hypothesis`, `blocker`,
  `unblocker`, `context`, `mechanism`, `failure_mode`, `oracle_verdict`);
  `relation` records carry the verbs. The engine's canonical `entity` and
  `relation` extents already expose both, so rules need no new base predicate.
- **Outcome as relation type.** The Datalog-visible outcome is the relation type
  (`verifies`, `falsifies`, `inconclusive_for`) from verdict to hypothesis;
  `oracle_kind`, `artifact_digest`, `outcome` and `boundary_conditions` are
  verdict entity `properties` (retained, content-addressed, not queryable).
- **Boundary conditions are first-class.** `boundary_condition(Verdict, Context)`
  links a verdict to context entities so `falsified_under(Mechanism, Context)`
  never turns a scoped negative into a flat ban.
- **Small rules.** Six rules, none with more than three body literals;
  intermediate predicates (`falsified`, `verified`, `retested`) carry the
  negations so the stratification is two levels and evaluation stays inside the
  default work limits.
- **Proposed stays proposed.** Relations carry `properties.status = proposed`.
  Candidates are derived rows with rule/premise provenance, never commands.

## Risks

- Entity/relation records have no lifecycle field, so "proposed" is a property
  convention. Consumers must treat unmarked verdicts as unreviewed. A schema
  slice should replace this.

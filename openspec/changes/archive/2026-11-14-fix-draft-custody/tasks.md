## 1. Isolate durable desktop sessions

- [x] 1.1 Persist drafts in unique session/version artifacts with an owned
  temporary and a durable per-session lease; readers never remove temporaries.
- [x] 1.2 Discover all bounded candidates, adopt an abandoned session safely,
  and support explicit selection/recovery when sessions conflict.
- [x] 1.3 Migrate valid legacy drafts byte-for-byte and quarantine malformed
  finals without losing source text.
- [x] 1.4 Make discard, save completion, and background completion conditional
  on the exact session/version/content identity; retain newer and other-session
  drafts.

## 2. Integrate complete retention and generation fences

- [x] 2.1 Plan every legacy and session final/temp/quarantine/owner-lock leaf and
  purge only artifacts owned by forgotten documents.
- [x] 2.2 Independently audit the bounded participant tree; fail closed on
  unknown/inaccessible entries and symlink/path escapes, and preserve unrelated
  documents.
- [x] 2.3 Order every generation advance and participant write as workspace
  file-lock before SQLite writer lock; prevent stale-editor resurrection.

## 3. Regressions

- [x] 3.1 Cover independent drafts, explicit recovery, restart adoption, legacy
  byte preservation, and preservation of newer background text through
  production controller APIs and independent filesystem inspection.
- [x] 3.2 Cover a flushed interrupted temporary, real production quarantine,
  complete forget receipts, unrelated document preservation, and unknown or
  symlinked participant entries through the production retention engine.
- [x] 3.3 Cover the shared-write/generation-barrier lock order without an
  ignored deadlock timeout; preserve canonical CAS and existing publication
  conflict outcomes.

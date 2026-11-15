# Tasks

- [x] 1.1 Implement pure civil-date/TZif decoding and local-time fallback; verified by hand-built TZif/footer tests, calendar boundary tests and shell fallback-status behavior.
- [x] 1.2 Add validated per-vault daily settings and idempotent path creation from `Daily.md` or a plain heading; verified by persistence, repeated-open shell tests and passing daily acceptance cases.
- [x] 1.3 Add today, previous and next palette commands plus `Ctrl+Alt+D`; verified by palette, shortcut and missing-date navigation shell tests.
- [x] 1.4 Resolve date-only wiki links; verified by the passing `date-only-links-resolve-to-journal-notes` acceptance case.
- [x] 1.5 Register `daily-notes` and `ui/daily`; verified by strict OpenSpec validation and the acceptance runner.

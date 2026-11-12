//! Behavioral document-authoring suites over real workspaces and blobs.
#![allow(unknown_lints, no_unwrap)]
// documented boundary allowance
// Octet structural exception: domain-qualified names and macro-only imports are intentional

// The suite uses constant fixture identities; failures are harness defects.
// test/fixture code fails by panic, not a production path
#![allow(clippy::expect_used)]

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

struct Harness {
    temp: tempfile::TempDir,
    workspace: mneme_store::Workspace,
}

impl Harness {
    fn new() -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        let mut workspace = mneme_store::Workspace::create(
            temp.path(),
            mneme_store::WorkspaceConfig {
                clock: Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(1_000),
                )),
                faults: Box::new(mneme_store::NoFaults),
            },
        )
        .map_err(store_text)?;
        let base = workspace.current_revision().map_err(store_text)?;
        workspace
            .commit(mneme_store::CommitCommand {
                base,
                actor: "evaluation-runner".to_owned(),
                scope: scope(),
                idempotency_key: "entity".to_owned(),
                records: vec![mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: mneme_core::fixtures::entity_id(),
                    revision_id: rev(0x0b),
                    predecessor: None,
                    scope: scope(),
                    payload: mneme_core::fixtures::entity().payload,
                }],
                source_blobs: Vec::new(),
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map_err(store_text)?;
        Ok(Harness { temp, workspace })
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        mneme_store::payload::publish_working_file(self.temp.path(), path, bytes)
            .map_err(store_text)
    }

    fn request(
        &self,
        key: &str,
        document: Option<mneme_core::RecordId>,
        path: &str,
    ) -> mneme_doc::ImportRequest {
        mneme_doc::ImportRequest {
            actor: "evaluation-runner".to_owned(),
            scope: scope(),
            base_revision: self.workspace.current_revision().expect("base"),
            idempotency_key: key.to_owned(),
            document_id: document,
            path: path.to_owned(),
            title: None,
            policy: mneme_doc::DocumentPolicy {
                allowed_roots: vec![String::new()],
                max_depth: 8,
                max_inputs: 64,
                max_total_source_bytes: 4 * 1024 * 1024,
                max_expanded_bytes: 8 * 1024 * 1024,
                max_time_ms: 1_000,
            },
            render_config: mneme_doc::RenderConfig {
                version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                include_entity_metadata: true,
                max_output_bytes: 8 * 1024 * 1024,
                max_time_ms: 1_000,
            },
        }
    }

    fn import(
        &mut self,
        request: mneme_doc::ImportRequest,
    ) -> Result<mneme_doc::DocumentRevision, String> {
        mneme_doc::Documents::new(&mut self.workspace)
            .import_working_file(request)
            .map_err(document_text)
    }
}

fn store_text(error: mneme_store::Failure) -> String {
    error.to_string()
}

fn document_text(error: mneme_doc::DocumentError) -> String {
    error.to_string()
}

fn run_import(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "exact-source-and-stable-identity" => {
            let mut harness = Harness::new()?;
            let source = b"= Imported\r\n:entity-id: 01010101010101010101010101010101\r\n\r\nExact trailing spaces.  \r\n";
            harness.write("docs/import.adoc", source)?;
            let first = harness.import(harness.request("import", None, "docs/import.adoc"))?;
            if first.entity != Some(mneme_core::fixtures::entity_id()) {
                return Err("binding was not retained".to_owned());
            }
            let bytes = mneme_doc::Documents::new(&mut harness.workspace)
                .source_bytes(first.document_id)
                .map_err(document_text)?;
            if bytes != source {
                return Err("source bytes were normalized".to_owned());
            }
            let base = harness.workspace.current_revision().map_err(store_text)?;
            let moved = mneme_doc::Documents::new(&mut harness.workspace)
                .move_document(mneme_doc::MoveRequest {
                    actor: "evaluation-runner".to_owned(),
                    scope: scope(),
                    base_revision: base,
                    idempotency_key: "move".to_owned(),
                    document_id: first.document_id,
                    title: None,
                    path: "docs/moved.adoc".to_owned(),
                })
                .map_err(document_text)?;
            if moved.document_id != first.document_id || moved.source != first.source {
                return Err("move changed document identity or source".to_owned());
            }
            Ok(())
        }
        "invalid-external-edit-keeps-prior-source" => {
            let mut harness = Harness::new()?;
            let source = b"= Prior\n\nAccepted body.\n";
            harness.write("docs/edit.adoc", source)?;
            let first = harness.import(harness.request("first", None, "docs/edit.adoc"))?;
            harness.write("docs/edit.adoc", b"= Prior\n:entity-id: bad\n\nBroken.\n")?;
            let request = harness.request("bad", Some(first.document_id), "docs/edit.adoc");
            if !matches!(
                mneme_doc::Documents::new(&mut harness.workspace).import_working_file(request),
                Err(mneme_doc::DocumentError::Diagnostics(_))
            ) {
                return Err("invalid external edit was accepted".to_owned());
            }
            let bytes = mneme_doc::Documents::new(&mut harness.workspace)
                .source_bytes(first.document_id)
                .map_err(document_text)?;
            if bytes != source {
                return Err("prior committed source changed".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown documents/import expectation {other:?}")),
    }
}

fn run_anchors(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "explicit-anchor-exact-span" => {
            let mut harness = Harness::new()?;
            let source = b"= Anchors\n\n[[intro,Introduction]]\nOpening.\n";
            harness.write("docs/anchors.adoc", source)?;
            let imported = harness.import(harness.request("anchors", None, "docs/anchors.adoc"))?;
            let anchors = mneme_doc::Documents::new(&mut harness.workspace)
                .anchors(imported.document_id)
                .map_err(document_text)?;
            if anchors.len() != 1 || anchors[0].anchor != "intro" {
                return Err("explicit anchor was not recorded".to_owned());
            }
            let span = anchors[0].span.expect("span");
            let excerpt = &source[usize::try_from(span.start()).expect("span start")
                ..=usize::try_from(span.end()).expect("span end")];
            if excerpt != b"[[intro,Introduction]]" {
                return Err("anchor span does not identify the directive".to_owned());
            }
            Ok(())
        }
        "repeated-include-single-provenance" => {
            let mut harness = Harness::new()?;
            harness.write("docs/part.adoc", b"= Part\n\nShared sentence.\n")?;
            let part = harness.import(harness.request("part", None, "docs/part.adoc"))?;
            harness.write(
                "docs/root.adoc",
                b"= Root\n\ninclude::part.adoc[]\n\ninclude::part.adoc[]\n",
            )?;
            let root = harness.import(harness.request("root", None, "docs/root.adoc"))?;
            let candidates = mneme_doc::Documents::new(&mut harness.workspace)
                .extract_proposals(root.document_id)
                .map_err(document_text)?;
            let shared = candidates
                .iter()
                .filter(|candidate| candidate.text.contains("Shared sentence"))
                .collect::<Vec<_>>();
            if shared.len() != 1 || shared[0].occurrences.len() != 2 {
                return Err("repeated include created independent extraction tests".to_owned());
            }
            if shared[0].source != part.source {
                return Err("included extraction lost origin provenance".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown documents/anchors expectation {other:?}")),
    }
}

fn run_preview(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "sanitized-active-content" => {
            let mut harness = Harness::new()?;
            let source = b"= Safe\n:entity-id: 01010101010101010101010101010101\n\n<script>alert(1)</script>\n\nlink:javascript:alert(1)[bad]\n\nimage:https://example.invalid/x.png[alt]\n\npass:[secret]\n";
            harness.write("docs/safe.adoc", source)?;
            let imported = harness.import(harness.request("safe", None, "docs/safe.adoc"))?;
            let preview = mneme_doc::Documents::new(&mut harness.workspace)
                .preview(
                    imported.document_id,
                    None,
                    mneme_doc::RenderConfig {
                        version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                        include_entity_metadata: true,
                        max_output_bytes: 8 * 1024 * 1024,
                        max_time_ms: 1_000,
                    },
                )
                .map_err(document_text)?;
            if preview.html.contains("<script")
                || preview.html.contains("href=\"javascript:")
                || preview.html.contains("onerror=")
            {
                return Err("active content reached preview HTML".to_owned());
            }
            if !preview.html.contains("data-projection=\"entity-metadata\"") {
                return Err("generated metadata was not labelled as a projection".to_owned());
            }
            if !preview
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "external-asset-not-fetched")
            {
                return Err("external asset was not diagnosed".to_owned());
            }
            Ok(())
        }
        "historical-include-uses-pinned-source" => {
            let mut harness = Harness::new()?;
            harness.write("docs/part.adoc", b"= Part\n\nold included\n")?;
            let part = harness.import(harness.request("part", None, "docs/part.adoc"))?;
            harness.write("docs/root.adoc", b"= Root\n\ninclude::part.adoc[]\n")?;
            let root = harness.import(harness.request("root", None, "docs/root.adoc"))?;
            let old_revision = root.workspace_revision;
            harness.write("docs/part.adoc", b"= Part\n\nnew included\n")?;
            harness.import(harness.request("part-2", Some(part.document_id), "docs/part.adoc"))?;
            let historical = mneme_doc::Documents::new(&mut harness.workspace)
                .preview(
                    root.document_id,
                    Some(old_revision),
                    mneme_doc::RenderConfig {
                        version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                        include_entity_metadata: true,
                        max_output_bytes: 8 * 1024 * 1024,
                        max_time_ms: 1_000,
                    },
                )
                .map_err(document_text)?;
            if !historical.html.contains("old included") || historical.html.contains("new included")
            {
                return Err("historical preview used a moving include".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown documents/preview expectation {other:?}")),
    }
}

fn run_conflicts(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "binding-conflict-and-stale-base-refused" => {
            let mut harness = Harness::new()?;
            let valid = b"= Stable\n\nfirst\n";
            harness.write("docs/stable.adoc", valid)?;
            let first = harness.import(harness.request("first", None, "docs/stable.adoc"))?;
            harness.write(
                "docs/conflict.adoc",
                b"= Conflict\n:entity-id: 01010101010101010101010101010101\n:entity-id: 02020202020202020202020202020202\n\nbody\n",
            )?;
            let conflict_request = harness.request("conflict", None, "docs/conflict.adoc");
            let invalid = mneme_doc::Documents::new(&mut harness.workspace)
                .validate_working_file(conflict_request)
                .map_err(document_text)?;
            if invalid.valid {
                return Err("conflicting binding validation passed".to_owned());
            }
            harness.write("docs/stable.adoc", b"= Stable\n\nsecond\n")?;
            let second = harness.import(harness.request(
                "second",
                Some(first.document_id),
                "docs/stable.adoc",
            ))?;
            let mut stale = harness.request("stale", Some(first.document_id), "docs/stable.adoc");
            stale.base_revision = first.workspace_revision;
            if !matches!(
                mneme_doc::Documents::new(&mut harness.workspace).import_working_file(stale),
                Err(mneme_doc::DocumentError::Store(
                    mneme_store::Failure::StaleBase { .. }
                ))
            ) {
                return Err("stale base was not refused".to_owned());
            }
            if second.document_id != first.document_id {
                return Err("update changed document identity".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown documents/conflicts expectation {other:?}")),
    }
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn load_and_run(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
    suite: &str,
    capability: &str,
    run: fn(&std::path::Path, &crate::cases::Case) -> Result<(), String>,
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        outcomes.reserve(cases.len());
        for case in cases {
            outcomes.push(crate::suites::finish(&case, run(root, &case)));
        }
    }
    Ok(crate::summary::SuiteOutcome::from_cases(
        suite, capability, outcomes,
    ))
}

/// Import and exact-source suite.
pub fn import(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "documents/import",
        "document-authoring",
        run_import,
    )
}

/// Anchors and extraction provenance suite.
pub fn anchors(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "documents/anchors",
        "document-authoring",
        run_anchors,
    )
}

/// Restricted preview and include pinning suite.
pub fn preview(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "documents/preview",
        "document-authoring",
        run_preview,
    )
}

/// Conflict and stale-base suite.
pub fn conflicts(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "documents/conflicts",
        "document-authoring",
        run_conflicts,
    )
}

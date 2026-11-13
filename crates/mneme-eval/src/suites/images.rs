//! Image attachment acceptance over canonical sources, documents and the agent API.

const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAACCAIAAADwyuo0AAAAE0lEQVR4nGP4z8AARGDiPwMyBwBnsgf5Q2OaZwAAAABJRU5ErkJggg==";
const ACTOR: &str = "image-evaluation";

fn scope() -> Result<mneme_core::ScopeId, String> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "images").map_err(str::to_owned)
}

fn bytes() -> Result<Vec<u8>, String> {
    mneme_core::base64::decode(PNG).map_err(|error| error.to_string())
}

struct Space {
    workspace: mneme_store::Workspace,
    directory: tempfile::TempDir,
}

impl Space {
    fn new() -> Result<Self, String> {
        let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
        let workspace = mneme_store::Workspace::create(
            directory.path(),
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(1000),
                )),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .map_err(|error| error.to_string())?;
        Ok(Space {
            workspace,
            directory,
        })
    }

    fn import(&mut self, input: &[u8]) -> Result<mneme_doc::images::Imported, String> {
        let request = mneme_doc::images::ImportRequest {
            actor: ACTOR.to_owned(),
            scope: scope()?,
            base: self
                .workspace
                .current_revision()
                .map_err(|error| error.to_string())?,
            key: "image-fixture".to_owned(),
        };
        mneme_doc::images::import(&mut self.workspace, request, input)
            .map_err(|error| error.to_string())
    }

    fn note(
        &mut self,
        pin: mneme_doc::SourcePin,
        caption: &str,
    ) -> Result<mneme_doc::DocumentRevision, String> {
        let body = format!(
            "= Image note\n\nimage::{}[{caption}]\n",
            mneme_doc::images::target(pin)
        );
        let request = mneme_doc::ImportRequest {
            actor: ACTOR.to_owned(),
            scope: scope()?,
            base_revision: self
                .workspace
                .current_revision()
                .map_err(|error| error.to_string())?,
            idempotency_key: "image-note".to_owned(),
            document_id: None,
            path: "image-note.adoc".to_owned(),
            title: None,
            policy: mneme_doc::DocumentPolicy {
                allowed_roots: vec![String::new()],
                max_depth: 8,
                max_inputs: 64,
                max_total_source_bytes: 4 * 1024 * 1024,
                max_expanded_bytes: 8 * 1024 * 1024,
                max_time_ms: 1_000,
            },
            render_config: Self::preview_config(),
        };
        mneme_doc::Documents::new(&mut self.workspace)
            .save_source(request, body.as_bytes())
            .map_err(|error| error.to_string())
    }

    fn preview(
        &mut self,
        note: &mneme_doc::DocumentRevision,
    ) -> Result<mneme_doc::PreviewArtifact, String> {
        mneme_doc::Documents::new(&mut self.workspace)
            .preview(
                note.document_id,
                Some(note.workspace_revision),
                Self::preview_config(),
            )
            .map_err(|error| error.to_string())
    }

    fn preview_config() -> mneme_doc::RenderConfig {
        mneme_doc::RenderConfig {
            version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
            include_entity_metadata: true,
            max_output_bytes: 8 * 1024 * 1024,
            max_time_ms: 1_000,
        }
    }

    fn forget(&mut self, pin: mneme_doc::SourcePin) -> Result<(), String> {
        let request = mneme_retention::Request {
            actor: ACTOR.to_owned(),
            scope: scope()?,
            base_revision: self
                .workspace
                .current_revision()
                .map_err(|error| error.to_string())?,
            idempotency_key: "forget-image".to_owned(),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(pin.source),
            effective: None,
            policy: mneme_retention::Policy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        };
        mneme_retention::Engine::new(&mut self.workspace)
            .execute(request)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    fn service(&self) -> Result<mneme_api::ApiService, String> {
        let path = self.directory.path().join("image-session.json");
        let session = serde_json::json!({"principal": ACTOR, "workspace_root": self.directory.path(), "scopes": ["project:images"]});
        std::fs::write(&path, session.to_string()).map_err(|error| error.to_string())?;
        let session = mneme_api::LocalSession::load(&path).map_err(|error| error.to_string())?;
        Ok(mneme_api::ApiService::new(session))
    }
}

fn read_command(pin: mneme_doc::SourcePin) -> Result<mneme_api::ApiCommand, String> {
    Ok(mneme_api::ApiCommand::ImageRead {
        request_id: "image-read".to_owned(),
        scope: scope()?,
        source: pin.source,
        source_revision: pin.revision,
        revision: None,
    })
}

fn malformed(_case: &crate::cases::Case) -> Result<(), String> {
    let mut space = Space::new()?;
    let before = space
        .workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    if space.import(b"not a PNG despite its name").is_ok() {
        return Err("malformed image was imported".to_owned());
    }
    let after = space
        .workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    if before != after {
        return Err("rejected image changed the workspace".to_owned());
    }
    Ok(())
}

fn retained(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let caption = crate::suites::datalog::expected_text(expectation, "caption", case)?;
    let mut space = Space::new()?;
    let input = bytes()?;
    let file = space.directory.path().join("original.png");
    std::fs::write(&file, &input).map_err(|error| error.to_string())?;
    let captured = mneme_doc::images::read_file(&file).map_err(|error| error.to_string())?;
    let imported = space.import(&captured)?;
    std::fs::write(&file, b"replaced after capture").map_err(|error| error.to_string())?;
    let loaded = mneme_doc::images::load(&mut space.workspace, &scope()?, imported.pin, None)
        .map_err(|error| error.to_string())?;
    if loaded.bytes != input {
        return Err("retained image followed the external file".to_owned());
    }
    let replay = space.import(&input)?;
    if replay.pin != imported.pin {
        return Err("retry produced a new source identity".to_owned());
    }
    let note = space.note(imported.pin, &caption)?;
    let preview = space.preview(&note)?;
    if !preview.html.contains(PNG) || !preview.html.contains(&caption) {
        return Err("safe preview lost retained pixels or authored caption".to_owned());
    }
    Ok(())
}

fn scoped_api(_case: &crate::cases::Case) -> Result<(), String> {
    let mut space = Space::new()?;
    let imported = space.import(&bytes()?)?;
    let service = space.service()?;
    let visible = service.execute(&read_command(imported.pin)?);
    let data = visible
        .value
        .as_dictionary()
        .and_then(|fields| fields.get(&mneme_core::Value::symbol("data")))
        .and_then(mneme_core::Value::as_dictionary);
    let actual = data
        .and_then(|fields| fields.get(&mneme_core::Value::symbol("bytes")))
        .and_then(mneme_core::Value::as_bytes);
    let expected = bytes()?;
    if !visible.ok || actual != Some(expected.as_slice()) {
        return Err("authorized agent did not read exact original bytes".to_owned());
    }
    let other = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "private-images")
        .map_err(str::to_owned)?;
    let request = mneme_doc::images::ImportRequest {
        actor: ACTOR.to_owned(),
        scope: other,
        base: space
            .workspace
            .current_revision()
            .map_err(|error| error.to_string())?,
        key: "foreign-image".to_owned(),
    };
    let foreign = mneme_doc::images::import(&mut space.workspace, request, &expected)
        .map_err(|error| error.to_string())?;
    let denied = service.execute(&read_command(foreign.pin)?);
    let missing = service.execute(&read_command(mneme_doc::SourcePin {
        source: mneme_core::RecordId::from_bytes([0x7f; 16]),
        revision: mneme_core::RevisionId::from_bytes([0x7e; 16]),
    })?);
    if denied.ok || missing.ok || denied.value != missing.value {
        return Err("image read disclosed another scope or distinguished its identity".to_owned());
    }
    Ok(())
}

fn erased(_case: &crate::cases::Case) -> Result<(), String> {
    let mut space = Space::new()?;
    let imported = space.import(&bytes()?)?;
    let note = space.note(imported.pin, "Beacon at dusk")?;
    if !space.preview(&note)?.html.contains(PNG) {
        return Err("image was not visible before forget".to_owned());
    }
    space.forget(imported.pin)?;
    if mneme_doc::images::load(
        &mut space.workspace,
        &scope()?,
        imported.pin,
        Some(note.workspace_revision),
    )
    .is_ok()
    {
        return Err("historical image read bypassed forget".to_owned());
    }
    let preview = space.preview(&note)?;
    if preview.html.contains(PNG) || preview.html.contains("data:image/") {
        return Err("historical preview resurrected forgotten pixels".to_owned());
    }
    if !preview.html.contains("Beacon at dusk") {
        return Err("forget silently removed independent authored caption".to_owned());
    }
    let response = space.service()?.execute(&read_command(imported.pin)?);
    if response.ok {
        return Err("agent returned a forgotten image".to_owned());
    }
    Ok(())
}

fn caption(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let text = crate::suites::datalog::expected_text(expectation, "caption", case)?;
    let query = crate::suites::datalog::expected_text(expectation, "query", case)?;
    let mut space = Space::new()?;
    let imported = space.import(&bytes()?)?;
    let note = space.note(imported.pin, &text)?;
    let request = mneme_recall::Request::lexical(
        ACTOR,
        scope()?,
        note.workspace_revision,
        mneme_core::Timestamp::from_nanos(2000),
        &query,
    );
    let response = mneme_recall::Service::new(&mut space.workspace)
        .recall(request)
        .map_err(|error| error.to_string())?;
    if !response.candidates.iter().any(|candidate| {
        candidate.source == Some(note.source.source) && candidate.text.contains(&text)
    }) {
        return Err("authored caption is not retrievable as its note source".to_owned());
    }
    if response.modes.iter().all(|mode| mode.coverage.complete) {
        return Err("text-only recall claimed full image coverage".to_owned());
    }
    if response
        .candidates
        .iter()
        .any(|candidate| candidate.source == Some(imported.pin.source) && candidate.quote)
    {
        return Err("image pixels were represented as text evidence".to_owned());
    }
    Ok(())
}

const SCENARIOS: &[crate::suites::datalog::Scenario] = &[
    crate::suites::datalog::Scenario {
        id: "malformed-image-no-commit",
        expect: "malformed-refusal",
        run: malformed,
    },
    crate::suites::datalog::Scenario {
        id: "retained-image-preview",
        expect: "exact-retention",
        run: retained,
    },
    crate::suites::datalog::Scenario {
        id: "scoped-agent-image-read",
        expect: "scope-isolation",
        run: scoped_api,
    },
    crate::suites::datalog::Scenario {
        id: "forgotten-image-withheld",
        expect: "forget-barrier",
        run: erased,
    },
    crate::suites::datalog::Scenario {
        id: "caption-recall-is-text",
        expect: "caption-attribution",
        run: caption,
    },
];

pub fn attachments(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    crate::suites::datalog::run_scenarios(
        fixtures,
        "images/attachments",
        "image-attachments",
        SCENARIOS,
    )
}

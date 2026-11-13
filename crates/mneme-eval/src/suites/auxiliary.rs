//! Behavioral checks for auxiliary weighted rank fusion through production recall.

const ACTOR: &str = "evaluation-runner";
const SCOPE: &str = "auxiliary-fusion";

struct Document {
    byte: u8,
    text: String,
}

struct Space {
    workspace: mneme_store::Workspace,
    _directory: tempfile::TempDir,
}

impl Space {
    fn with(documents: &[Document]) -> Result<Self, String> {
        let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
        let workspace = mneme_store::Workspace::create(
            directory.path(),
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(1_000),
                )),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .map_err(|error| error.to_string())?;
        let mut space = Space {
            workspace,
            _directory: directory,
        };
        space.add(documents)?;
        Ok(space)
    }

    fn add(&mut self, documents: &[Document]) -> Result<(), String> {
        let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, SCOPE)
            .map_err(|error| error.to_string())?;
        let mut records = Vec::with_capacity(documents.len());
        let mut source_blobs = Vec::with_capacity(documents.len());
        for document in documents {
            let record = mneme_core::RecordId::from_bytes([document.byte; 16]);
            let mut revision_bytes = [document.byte; 16];
            revision_bytes[0] = 0xee;
            let revision = mneme_core::RevisionId::from_bytes(revision_bytes);
            let (envelope, blob) = mneme_memory::build_source(
                record,
                revision,
                &scope,
                mneme_memory::SourceOptions {
                    bytes: document.text.as_bytes(),
                    media_type: "text/plain",
                    entity: None,
                    path_hint: None,
                },
            )
            .map_err(|error| error.to_string())?;
            records.push(envelope);
            source_blobs.push(blob);
        }
        let base = self
            .workspace
            .current_revision()
            .map_err(|error| error.to_string())?;
        self.workspace
            .commit(mneme_store::CommitCommand {
                base,
                actor: ACTOR.to_owned(),
                scope,
                idempotency_key: "auxiliary-fusion-fixture".to_owned(),
                records,
                source_blobs,
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    fn recall(
        &mut self,
        query: &str,
        modes: std::collections::BTreeSet<mneme_recall::Mode>,
    ) -> Result<mneme_recall::Response, String> {
        let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, SCOPE)
            .map_err(|error| error.to_string())?;
        let revision = self
            .workspace
            .current_revision()
            .map_err(|error| error.to_string())?;
        let mut request = mneme_recall::Request::lexical(
            ACTOR,
            scope,
            revision,
            mneme_core::Timestamp::from_nanos(2_000),
            query,
        );
        request.modes = modes;
        request.max_items = 8;
        request.max_quote_bytes = 1024;
        request.max_context_bytes = 8192;
        mneme_recall::Service::new(&mut self.workspace)
            .recall(request)
            .map_err(|error| error.to_string())
    }
}

fn lexical_dominates_fuzzy(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let query = crate::suites::datalog::expected_text(expectation, "query", case)?;
    let exact_text = crate::suites::datalog::expected_text(expectation, "exact-text", case)?;
    let fuzzy_text = crate::suites::datalog::expected_text(expectation, "fuzzy-text", case)?;
    let exact_marker = crate::suites::datalog::expected_text(expectation, "exact-marker", case)?;
    let fuzzy_marker = crate::suites::datalog::expected_text(expectation, "fuzzy-marker", case)?;
    let docs = [
        Document {
            byte: 0x71,
            text: exact_text,
        },
        Document {
            byte: 0x72,
            text: fuzzy_text,
        },
    ];
    let mut space = Space::with(&docs)?;
    let response = space.recall(
        &query,
        std::collections::BTreeSet::from([mneme_recall::Mode::Lexical, mneme_recall::Mode::Vector]),
    )?;
    let exact = response
        .candidates
        .iter()
        .find(|candidate| candidate.text.contains(&exact_marker))
        .ok_or_else(|| "the exact lexical evidence did not enter the mixed ranking".to_owned())?;
    let fuzzy = response
        .candidates
        .iter()
        .find(|candidate| candidate.text.contains(&fuzzy_marker))
        .ok_or_else(|| "the fuzzy vector distractor did not enter the mixed ranking".to_owned())?;
    let exact_vector = exact
        .score_components
        .get(mneme_recall::Mode::Vector.name())
        .ok_or_else(|| "the exact candidate lost its raw vector score".to_owned())?;
    let fuzzy_vector = fuzzy
        .score_components
        .get(mneme_recall::Mode::Vector.name())
        .ok_or_else(|| "the fuzzy candidate lost its raw vector score".to_owned())?;
    let exact_lexical_rrf = exact
        .score_components
        .get("rrf-lexical")
        .ok_or_else(|| "the exact candidate has no lexical RRF contribution".to_owned())?;
    let fuzzy_vector_rrf = fuzzy
        .score_components
        .get("rrf-vector")
        .ok_or_else(|| "the fuzzy candidate has no vector RRF contribution".to_owned())?;
    if fuzzy_vector <= exact_vector {
        return Err("fixture did not make the fuzzy distractor vector-stronger".to_owned());
    }
    if exact.score <= fuzzy.score || exact_lexical_rrf <= fuzzy_vector_rrf {
        return Err("fuzzy vector evidence displaced exact lexical evidence".to_owned());
    }
    if (exact_lexical_rrf / fuzzy_vector_rrf - 4.0).abs() > 1e-12 {
        return Err("same-rank lexical evidence did not receive fourfold influence".to_owned());
    }
    Ok(())
}

fn zero_lexical_vector_rescue(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let query = crate::suites::datalog::expected_text(expectation, "query", case)?;
    let fuzzy_text = crate::suites::datalog::expected_text(expectation, "fuzzy-text", case)?;
    let fuzzy_marker = crate::suites::datalog::expected_text(expectation, "fuzzy-marker", case)?;
    let document = Document {
        byte: 0x73,
        text: fuzzy_text,
    };
    let mut space = Space::with(&[document])?;
    let response = space.recall(
        &query,
        std::collections::BTreeSet::from([mneme_recall::Mode::Lexical, mneme_recall::Mode::Vector]),
    )?;
    let candidate = response
        .candidates
        .iter()
        .find(|candidate| candidate.text.contains(&fuzzy_marker))
        .ok_or_else(|| "vector-only recall did not rescue the typo query".to_owned())?;
    if candidate
        .score_components
        .contains_key(mneme_recall::Mode::Lexical.name())
        || candidate
            .score_components
            .get(mneme_recall::Mode::Vector.name())
            .is_none_or(|score| *score <= 0.0)
        || candidate
            .score_components
            .get("rrf-vector")
            .is_none_or(|score| *score <= 0.0)
    {
        return Err("vector-only rescue lost its raw score or RRF contribution".to_owned());
    }
    let contribution = candidate
        .score_components
        .get("rrf-vector")
        .copied()
        .unwrap_or(0.0);
    if (contribution - 1.0 / 61.0).abs() > 1e-12 {
        return Err("empty-lexical rescue was downweighted".to_owned());
    }
    Ok(())
}

const SCENARIOS: &[crate::suites::datalog::Scenario] = &[
    crate::suites::datalog::Scenario {
        id: "lexical-dominates-fuzzy",
        expect: "lexical-dominance",
        run: lexical_dominates_fuzzy,
    },
    crate::suites::datalog::Scenario {
        id: "zero-lexical-vector-rescue",
        expect: "vector-rescue",
        run: zero_lexical_vector_rescue,
    },
];

/// Auxiliary weighted fusion over two real workspace-backed recall runs.
pub fn recall(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    crate::suites::datalog::run_scenarios(
        fixtures,
        "recall/auxiliary",
        "auxiliary-rank-fusion",
        SCENARIOS,
    )
}

//! Lexical relevance through production recall: rarity weighting, stems,
//! statistics confined to the documents a request may read, and phrase
//! precedence.
//!
//! Every case commits plain source revisions into fresh scratch workspaces and
//! reads the lexical score recall reports for each source candidate. A case
//! that compares two workspaces also checks a control that must differ, so an
//! equality cannot pass because the statistics never mattered.

const ACTOR: &str = "evaluation-runner";
/// The scope every case queries.
const SCOPE: &str = "ranking";
/// A scope the request is not authorized to read.
const OTHER_SCOPE: &str = "ranking-other";

const COMMON: [Document; 5] = [
    Document::new(0x10, "What did I buy at the market? I bought apples."),
    Document::new(0x11, "What did I say to the plumber? I said Tuesday."),
    Document::new(0x12, "I did the laundry and asked what to cook."),
    Document::new(0x13, "What did I forget? I did not lock the shed."),
    Document::new(0x14, "I wonder what I did to the spare key."),
];
const RARE: Document = Document::new(0x15, "Sourdough starter notes: feed it flour twice a day.");

const JOINED: Document = Document::new(0x20, "I joined the choir last spring.");
const UNRELATED: Document = Document::new(0x21, "The quarterly report is due on Friday.");

const READABLE: [Document; 3] = [
    Document::new(0x30, "The kettle is in the garage next to the bikes."),
    Document::new(0x31, "The garage door sticks in cold weather."),
    Document::new(0x32, "Buy a new kettle for the office kitchen."),
];
const CROWD: [Document; 4] = [
    Document::new(0x40, "kettle garage kettle garage"),
    Document::new(0x41, "the garage kettle is old"),
    Document::new(0x42, "a kettle in every garage"),
    Document::new(0x43, "garage sale: one kettle"),
];
const FORGOTTEN: Document = Document::new(
    0x50,
    "The old kettle in the garage, the other kettle in the shed.",
);

const PHRASE: Document = Document::new(0x60, "We finally painted the garden shed green.");
const SCATTERED: Document = Document::new(
    0x61,
    "The shed holds tools; the garden needs the shed cleared; the garden and the shed both need work.",
);

/// One source document: the byte its identifiers repeat, and its text.
#[derive(Clone, Copy)]
struct Document {
    byte: u8,
    text: &'static str,
}

impl Document {
    const fn new(byte: u8, text: &'static str) -> Self {
        Document { byte, text }
    }

    fn record(self) -> mneme_core::RecordId {
        mneme_core::RecordId::from_bytes([self.byte; 16])
    }

    fn revision(self) -> mneme_core::RevisionId {
        let mut bytes = [self.byte; 16];
        bytes[0] = 0xee;
        mneme_core::RevisionId::from_bytes(bytes)
    }
}

/// One source candidate as lexical recall ranked it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ranked {
    record: mneme_core::RecordId,
    /// The bits of the lexical score, so equality is exact.
    score_bits: u64,
}

impl Ranked {
    fn score(self) -> f64 {
        f64::from_bits(self.score_bits)
    }
}

fn scope_named(local: &str) -> Result<mneme_core::ScopeId, String> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, local)
        .map_err(|error| format!("invalid scope {local}: {error}"))
}

/// A scratch workspace that is removed when the case ends.
struct Space {
    workspace: mneme_store::Workspace,
    _directory: tempfile::TempDir,
}

impl Space {
    fn new() -> Result<Self, String> {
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
        Ok(Space {
            workspace,
            _directory: directory,
        })
    }

    /// A workspace holding these documents in the case scope.
    fn with(documents: &[Document]) -> Result<Self, String> {
        let mut space = Space::new()?;
        space.add(SCOPE, documents)?;
        Ok(space)
    }

    /// Commit the documents as plain source revisions in one commit.
    fn add(&mut self, local: &str, documents: &[Document]) -> Result<(), String> {
        let scope = scope_named(local)?;
        let mut records = Vec::with_capacity(documents.len());
        let mut blobs = Vec::with_capacity(documents.len());
        for document in documents {
            let (record, blob) = mneme_memory::build_source(
                document.record(),
                document.revision(),
                &scope,
                mneme_memory::SourceOptions {
                    bytes: document.text.as_bytes(),
                    media_type: "text/plain",
                    entity: None,
                    path_hint: None,
                },
            )
            .map_err(|error| error.to_string())?;
            records.push(record);
            blobs.push(blob);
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
                idempotency_key: format!(
                    "ranking-{local}-{:02x}",
                    documents.first().map_or(0, |document| document.byte)
                ),
                records,
                source_blobs: blobs,
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    /// Forget one source through the retention engine.
    fn forget(&mut self, document: Document) -> Result<(), String> {
        let request = mneme_retention::Request {
            actor: ACTOR.to_owned(),
            scope: scope_named(SCOPE)?,
            base_revision: self
                .workspace
                .current_revision()
                .map_err(|error| error.to_string())?,
            idempotency_key: "ranking-forget".to_owned(),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(document.record()),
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

    /// The source candidates of a lexical request for the case scope, in rank
    /// order with their lexical scores. The request asks for every document,
    /// so packing never shortens the ranking.
    fn rank(&mut self, query: &str) -> Result<Vec<Ranked>, String> {
        let revision = self
            .workspace
            .current_revision()
            .map_err(|error| error.to_string())?;
        let mut request = mneme_recall::Request::lexical(
            ACTOR,
            scope_named(SCOPE)?,
            revision,
            mneme_core::Timestamp::from_nanos(2_000),
            query,
        );
        request.modes = std::collections::BTreeSet::from([mneme_recall::Mode::Lexical]);
        request.max_items = 64;
        request.max_quote_bytes = 32;
        request.max_context_bytes = 32 * 64;
        let response = mneme_recall::Service::new(&mut self.workspace)
            .recall(request)
            .map_err(|error| error.to_string())?;
        if !response.omissions.is_empty() {
            return Err(format!(
                "recall omitted {} candidates the case needs",
                response.omissions.len()
            ));
        }
        response
            .candidates
            .iter()
            .filter(|candidate| candidate.content_kind == mneme_recall::ContentKind::SourceExcerpt)
            .map(|candidate| {
                let record = candidate
                    .source
                    .ok_or_else(|| format!("source candidate {} names no source", candidate.id))?;
                let score = candidate
                    .score_components
                    .get(mneme_recall::Mode::Lexical.name())
                    .ok_or_else(|| format!("candidate {} has no lexical score", candidate.id))?;
                Ok(Ranked {
                    record,
                    score_bits: score.to_bits(),
                })
            })
            .collect()
    }

    /// The revision new fielded commits use as their base.
    fn revision(&mut self) -> Result<mneme_core::WorkspaceRevisionId, String> {
        self.workspace
            .current_revision()
            .map_err(|error| error.to_string())
    }

    /// Commit pre-built records and source blobs in one revision.
    fn commit_sources(
        &mut self,
        scope: mneme_core::ScopeId,
        idempotency_key: String,
        records: Vec<mneme_store::RecordDraft>,
        source_blobs: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<(), String> {
        let base = self.revision()?;
        self.workspace
            .commit(mneme_store::CommitCommand {
                base,
                actor: ACTOR.to_owned(),
                scope,
                idempotency_key,
                records,
                source_blobs,
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

/// The text of the document a ranked record names.
fn text_of(record: mneme_core::RecordId, documents: &[Document]) -> Result<&'static str, String> {
    documents
        .iter()
        .find(|document| document.record() == record)
        .map(|document| document.text)
        .ok_or_else(|| format!("recall returned {record}, which no case document holds"))
}

/// Require exactly `count` candidates.
fn require_count(ranked: &[Ranked], count: usize, label: &str) -> Result<(), String> {
    if ranked.len() == count {
        Ok(())
    } else {
        Err(format!(
            "{label}: {} source candidates, expected {count}",
            ranked.len()
        ))
    }
}

/// The distinct query stems a text contains.
fn shared_terms(query: &str, text: &str) -> usize {
    let query: std::collections::BTreeSet<String> =
        mneme_recall::lexical_terms(query).into_iter().collect();
    let text: std::collections::BTreeSet<String> =
        mneme_recall::lexical_terms(text).into_iter().collect();
    query.intersection(&text).count()
}

fn rarity(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let query = crate::suites::datalog::expected_text(expectation, "query", case)?;
    let first = crate::suites::datalog::expected_text(expectation, "first-contains", case)?;
    let mut documents = COMMON.to_vec();
    documents.push(RARE);
    let ranked = Space::with(&documents)?.rank(&query)?;
    require_count(
        &ranked,
        crate::suites::datalog::expected_count(expectation, "candidates", case)?,
        "rarity",
    )?;
    // The rare document shares fewer query terms than each common one, so only
    // weighting by rarity can put it first.
    let rare_shared = shared_terms(&query, RARE.text);
    if COMMON
        .iter()
        .any(|document| shared_terms(&query, document.text) <= rare_shared)
    {
        return Err("a common document shares no more query terms than the rare one".to_owned());
    }
    let top = ranked.first().ok_or("rarity: no candidate")?;
    let text = text_of(top.record, &documents)?;
    if text.contains(&first) {
        Ok(())
    } else {
        Err(format!(
            "the first candidate is {text:?}, not the one containing {first:?}"
        ))
    }
}

fn stemming(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let query = crate::suites::datalog::expected_text(expectation, "query", case)?;
    let expected = crate::suites::datalog::expected_text(expectation, "candidate-contains", case)?;
    let documents = [JOINED, UNRELATED];
    let surface = |text: &str| -> std::collections::BTreeSet<String> {
        text.to_lowercase()
            .split(|character: char| !character.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect()
    };
    if !surface(&query).is_disjoint(&surface(JOINED.text)) {
        return Err(
            "the query shares an exact word with the note, so it tests no stemming".to_owned(),
        );
    }
    let ranked = Space::with(&documents)?.rank(&query)?;
    require_count(
        &ranked,
        crate::suites::datalog::expected_count(expectation, "candidates", case)?,
        "stemming",
    )?;
    let texts = ranked
        .iter()
        .map(|candidate| text_of(candidate.record, &documents))
        .collect::<Result<Vec<_>, _>>()?;
    if texts.iter().any(|text| text.contains(&expected)) {
        Ok(())
    } else {
        Err(format!("no candidate contains {expected:?}: {texts:?}"))
    }
}

/// The scores of the readable documents in a ranking, in record order.
fn readable_scores(ranked: &[Ranked]) -> Vec<Ranked> {
    let mut scores: Vec<Ranked> = ranked
        .iter()
        .copied()
        .filter(|candidate| {
            READABLE
                .iter()
                .any(|document| document.record() == candidate.record)
        })
        .collect();
    scores.sort_by_key(|candidate| candidate.record);
    scores
}

/// Require the case ranking to equal the reference exactly, and the control
/// ranking of the same readable documents to differ from it.
fn require_confined(
    case_ranking: &[Ranked],
    reference: &[Ranked],
    control: &[Ranked],
    count: usize,
) -> Result<(), String> {
    require_count(reference, count, "reference")?;
    if case_ranking != reference {
        return Err(format!(
            "scores changed: {case_ranking:?} against the reference {reference:?}"
        ));
    }
    if readable_scores(control) == readable_scores(reference) {
        return Err(
            "the control with the extra documents readable scored the same, so the statistics were never exercised"
                .to_owned(),
        );
    }
    Ok(())
}

fn scoped_statistics(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let query = crate::suites::datalog::expected_text(expectation, "query", case)?;
    let count = crate::suites::datalog::expected_count(expectation, "candidates", case)?;
    let reference = Space::with(&READABLE)?.rank(&query)?;
    let mut hidden = Space::with(&READABLE)?;
    hidden.add(OTHER_SCOPE, &CROWD)?;
    let hidden = hidden.rank(&query)?;
    let mut control = Space::with(&READABLE)?;
    control.add(SCOPE, &CROWD)?;
    let control = control.rank(&query)?;
    require_confined(&hidden, &reference, &control, count)
}

fn forget_statistics(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let query = crate::suites::datalog::expected_text(expectation, "query", case)?;
    let count = crate::suites::datalog::expected_count(expectation, "candidates", case)?;
    let reference = Space::with(&READABLE)?.rank(&query)?;
    let mut held = READABLE.to_vec();
    held.push(FORGOTTEN);
    let mut forgotten = Space::with(&held)?;
    let before = forgotten.rank(&query)?;
    if before
        .iter()
        .all(|candidate| candidate.record != FORGOTTEN.record())
    {
        return Err("the source to forget was not ranked before the forget".to_owned());
    }
    forgotten.forget(FORGOTTEN)?;
    let after = forgotten.rank(&query)?;
    require_confined(&after, &reference, &before, count)
}

fn phrase_first(case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let query = crate::suites::datalog::expected_text(expectation, "query", case)?;
    let first = crate::suites::datalog::expected_text(expectation, "first-contains", case)?;
    let documents = [PHRASE, SCATTERED];
    let ranked = Space::with(&documents)?.rank(&query)?;
    require_count(&ranked, 2, "phrase")?;
    let (top, other) = match ranked.as_slice() {
        [top, other] => (*top, *other),
        _ => return Err("phrase: expected two candidates".to_owned()),
    };
    if !text_of(top.record, &documents)?.contains(&first) {
        return Err(format!("the first candidate does not contain {first:?}"));
    }
    // The phrase document's weighted part is below the other document's, so the
    // phrase rule, not term weight, decides the order.
    if top.score() - 1.0 >= other.score() {
        return Err(format!(
            "the phrase document also outweighs the other ({} against {}), so the phrase rule is not exercised",
            top.score(),
            other.score()
        ));
    }
    Ok(())
}

const SCENARIOS: &[crate::suites::datalog::Scenario] = &[
    crate::suites::datalog::Scenario {
        id: "rare-term-outranks-common-terms",
        expect: "rarity-weighting",
        run: rarity,
    },
    crate::suites::datalog::Scenario {
        id: "inflected-forms-match",
        expect: "stemming",
        run: stemming,
    },
    crate::suites::datalog::Scenario {
        id: "other-scope-does-not-change-scores",
        expect: "scoped-statistics",
        run: scoped_statistics,
    },
    crate::suites::datalog::Scenario {
        id: "forgotten-source-does-not-change-scores",
        expect: "forget-statistics",
        run: forget_statistics,
    },
    crate::suites::datalog::Scenario {
        id: "exact-phrase-ranks-first",
        expect: "phrase-first",
        run: phrase_first,
    },
];

/// Lexical relevance: weighting, stems, confined statistics and phrases.
pub fn relevance(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    crate::suites::datalog::run_scenarios(
        fixtures,
        "recall/ranking",
        "lexical-relevance",
        SCENARIOS,
    )
}

const MULTI_FIELD_MAX_ITEMS: usize = 64;
const MULTI_FIELD_QUOTE_BYTES: usize = 64;
const MULTI_FIELD_TITLE_ID: u8 = 0x70;
const MULTI_FIELD_HEADING_ID: u8 = 0x71;
const MULTI_FIELD_BODY_ID: u8 = 0x72;
const MERGED_PATH_DOC_ID: u8 = 0x73;
const CODE_CAMEL_DOC_ID: u8 = 0x74;
const CODE_SNAKE_DOC_ID: u8 = 0x75;
const CODE_PROSE_DOC_ID: u8 = 0x76;
const SUITE_QUERY_NANOS: i64 = 2_000;

struct FieldedDoc {
    byte: u8,
    path_hint: Option<&'static str>,
    media_type: &'static str,
    text: &'static str,
}

impl FieldedDoc {
    fn record(&self) -> mneme_core::RecordId {
        mneme_core::RecordId::from_bytes([self.byte; 16])
    }

    fn revision(&self) -> mneme_core::RevisionId {
        let mut bytes = [self.byte; 16];
        bytes[0] = 0xee;
        mneme_core::RevisionId::from_bytes(bytes)
    }

    /// The source options this fielded document commits with.
    fn options(&self) -> mneme_memory::SourceOptions<'_> {
        mneme_memory::SourceOptions {
            bytes: self.text.as_bytes(),
            media_type: self.media_type,
            entity: None,
            path_hint: self.path_hint,
        }
    }
}

fn fielded_source(
    doc: &FieldedDoc,
    scope: &mneme_core::ScopeId,
) -> Result<(mneme_store::RecordDraft, mneme_store::SourceBlobDraft), String> {
    mneme_memory::build_source(doc.record(), doc.revision(), scope, doc.options())
        .map_err(|error| error.to_string())
}

fn commit_fielded_docs(space: &mut Space, docs: &[FieldedDoc]) -> Result<(), String> {
    let scope = scope_named(SCOPE)?;
    let mut records = Vec::with_capacity(docs.len());
    let mut blobs = Vec::with_capacity(docs.len());
    for doc in docs {
        let (record, blob) = fielded_source(doc, &scope)?;
        records.push(record);
        blobs.push(blob);
    }
    space.commit_sources(
        scope,
        format!(
            "ranking-fielded-{:02x}",
            docs.first().map_or(0, |doc| doc.byte)
        ),
        records,
        blobs,
    )
}

fn lexical_request(space: &mut Space, query: &str) -> Result<mneme_recall::Request, String> {
    let revision = space.revision()?;
    let mut request = mneme_recall::Request::lexical(
        ACTOR,
        scope_named(SCOPE)?,
        revision,
        mneme_core::Timestamp::from_nanos(SUITE_QUERY_NANOS),
        query,
    );
    request.modes = std::collections::BTreeSet::from([mneme_recall::Mode::Lexical]);
    request.max_items = MULTI_FIELD_MAX_ITEMS;
    request.max_quote_bytes = MULTI_FIELD_QUOTE_BYTES;
    request.max_context_bytes = MULTI_FIELD_QUOTE_BYTES.saturating_mul(MULTI_FIELD_MAX_ITEMS);
    Ok(request)
}

fn run_lexical_response(space: &mut Space, query: &str) -> Result<mneme_recall::Response, String> {
    let request = lexical_request(space, query)?;
    mneme_recall::Service::new(&mut space.workspace)
        .recall(request)
        .map_err(|error| error.to_string())
}

const MULTI_FIELD_DOCS: [FieldedDoc; 4] = [
    FieldedDoc {
        byte: MULTI_FIELD_TITLE_ID,
        path_hint: Some("notes/title.md"),
        media_type: "text/markdown",
        text: "# Conformal Calibration\n\nLong review discussing baseline distributions, sample variance, and daily experimental notes across vaults.",
    },
    FieldedDoc {
        byte: MULTI_FIELD_HEADING_ID,
        path_hint: Some("notes/heading.md"),
        media_type: "text/markdown",
        text: "# Daily Notes\n\n## Conformal Calibration\n\nLong review discussing baseline distributions, sample variance, and daily experimental notes across vaults.",
    },
    FieldedDoc {
        byte: MULTI_FIELD_BODY_ID,
        path_hint: Some("notes/body.md"),
        media_type: "text/markdown",
        text: "# Daily Notes\n\nLong review discussing conformal bounds, sample variance, and calibration notes across vaults.",
    },
    FieldedDoc {
        byte: MERGED_PATH_DOC_ID,
        path_hint: Some("manuals/cryostat_guide.txt"),
        media_type: "text/plain",
        text: "Operating checklist for the cryostat helium valve and pressure gauge.",
    },
];

const CODE_SYMBOL_DOCS: [FieldedDoc; 3] = [
    FieldedDoc {
        byte: CODE_CAMEL_DOC_ID,
        path_hint: Some("src/router.rs"),
        media_type: "text/plain",
        text: "pub fn resolveGraphPartition(nodes: u32) -> u32 { nodes }\n",
    },
    FieldedDoc {
        byte: CODE_SNAKE_DOC_ID,
        path_hint: Some("src/partition.rs"),
        media_type: "text/plain",
        text: "pub fn resolve_graph_partition(nodes: u32) -> u32 { nodes }\n",
    },
    FieldedDoc {
        byte: CODE_PROSE_DOC_ID,
        path_hint: Some("notes/meeting.txt"),
        media_type: "text/plain",
        text: "During the meeting we discussed how to resolve a large graph into a clean partition.\n",
    },
];

fn candidate_sources(response: &mneme_recall::Response) -> Vec<mneme_core::RecordId> {
    response
        .candidates
        .iter()
        .filter_map(|candidate| candidate.source)
        .collect()
}

fn require_index_version(response: &mneme_recall::Response, expected: &str) -> Result<(), String> {
    let version = response
        .modes
        .iter()
        .find(|mode| mode.mode == mneme_recall::Mode::Lexical)
        .and_then(|mode| mode.index_version.as_deref());
    if version == Some(expected) {
        Ok(())
    } else {
        Err(format!(
            "expected {expected} index version, got {version:?}"
        ))
    }
}

fn require_multi_field_order(response: &mneme_recall::Response) -> Result<(), String> {
    let order = candidate_sources(response);
    let expected = [
        MULTI_FIELD_DOCS[0].record(),
        MULTI_FIELD_DOCS[1].record(),
        MULTI_FIELD_DOCS[2].record(),
    ];
    if order == expected {
        return Ok(());
    }
    Err(format!(
        "multi-field order {order:?} did not match Title > Heading > Body {expected:?}"
    ))
}

fn require_single_source_slot(
    response: &mneme_recall::Response,
    record: mneme_core::RecordId,
) -> Result<(), String> {
    let matching = response
        .candidates
        .iter()
        .filter(|candidate| candidate.source == Some(record))
        .count();
    if matching == 1 {
        return Ok(());
    }
    Err(format!(
        "expected merged path-hint source to occupy 1 slot, got {matching}"
    ))
}

fn require_no_source_path_candidate(response: &mneme_recall::Response) -> Result<(), String> {
    if response
        .candidates
        .iter()
        .any(|candidate| candidate.id.starts_with("source-path:"))
    {
        return Err("retained UTF-8 source emitted a duplicate source-path candidate".to_owned());
    }
    Ok(())
}

/// Verify BM25F multi-field ranking (`TitleOrLabel > HeadingOrSymbol > BodyOrValue`)
/// and single-slot `source.path-hint` merging under `mneme-lexical-bm25f-v3`.
pub fn verify_multi_field_bm25f() -> Result<(), String> {
    let mut space = Space::new()?;
    commit_fielded_docs(&mut space, &MULTI_FIELD_DOCS)?;
    let response = run_lexical_response(&mut space, "calibration conformal")?;
    require_index_version(&response, "mneme-lexical-bm25f-v3")?;
    require_multi_field_order(&response)?;
    // Merged `path-hint` + body consumes exactly one candidate slot.
    let path_response = run_lexical_response(&mut space, "cryostat")?;
    require_single_source_slot(&path_response, MULTI_FIELD_DOCS[3].record())?;
    require_no_source_path_candidate(&path_response)
}

fn require_all_symbol_docs_match(space: &mut Space) -> Result<(), String> {
    let response = run_lexical_response(space, "resolve graph partition")?;
    let order = candidate_sources(&response);
    if order.len() != CODE_SYMBOL_DOCS.len() {
        return Err(format!(
            "expected all 3 symbol/prose docs to match, got {}",
            order.len()
        ));
    }
    if order.last() != Some(&CODE_SYMBOL_DOCS[2].record()) {
        return Err(format!(
            "expected plain prose doc last behind symbol definitions, got {order:?}"
        ));
    }
    Ok(())
}

fn require_camel_symbol_first(space: &mut Space) -> Result<(), String> {
    let response = run_lexical_response(space, "resolveGraphPartition")?;
    if candidate_sources(&response).first() == Some(&CODE_SYMBOL_DOCS[0].record()) {
        return Ok(());
    }
    Err("exact camelCase symbol query did not rank the camelCase definition first".to_owned())
}

fn require_snake_symbol_first(space: &mut Space) -> Result<(), String> {
    let response = run_lexical_response(space, "resolve_graph_partition")?;
    if candidate_sources(&response).first() == Some(&CODE_SYMBOL_DOCS[1].record()) {
        return Ok(());
    }
    Err("exact snake_case symbol query did not rank the snake_case definition first".to_owned())
}

/// Verify `#136` camelCase and snake_case code-symbol sub-tokenization and
/// `HeadingOrSymbol` boost over plain prose.
pub fn verify_code_symbol_boost() -> Result<(), String> {
    let mut space = Space::new()?;
    commit_fielded_docs(&mut space, &CODE_SYMBOL_DOCS)?;
    require_all_symbol_docs_match(&mut space)?;
    require_camel_symbol_first(&mut space)?;
    require_snake_symbol_first(&mut space)
}

#[cfg(test)]
mod bm25f_suite_tests {
    #[test]
    fn multi_field_and_merged_path_hint_pass() {
        assert_eq!(super::verify_multi_field_bm25f(), Ok(()));
    }

    #[test]
    fn code_symbol_camel_and_snake_case_passes() {
        assert_eq!(super::verify_code_symbol_boost(), Ok(()));
    }
}

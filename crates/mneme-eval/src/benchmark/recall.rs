//! One benchmark scene served by production recall.
//!
//! A scene's documents are committed into a fresh scratch workspace as source
//! revisions in one commit, and every query is ranked by one recall service so
//! the index is built once. Nothing benchmark-specific reaches the index: no
//! path hint, entity or label is attached to a source.

const ACTOR: &str = "benchmark-runner";
const SCOPE: &str = "benchmark";
const MEDIA_TYPE: &str = "text/plain";
/// The smallest quote recall accepts; the ranking, not the excerpt, is scored.
const QUOTE_BYTES: usize = 32;
/// A per-query time limit far above any observed query, so the limit never
/// shapes a ranking silently; a query that reaches it reports `incomplete`.
const TIME_LIMIT_MS: u128 = 600_000;

/// A recall configuration under test.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Configuration {
    /// Lexical mode only.
    Lexical,
    /// Character-trigram vector mode only.
    Vector,
    /// Both modes, combined by recall's reciprocal-rank fusion.
    Fused,
}

impl Configuration {
    fn modes(self) -> std::collections::BTreeSet<mneme_recall::Mode> {
        match self {
            Configuration::Lexical => [mneme_recall::Mode::Lexical].into_iter().collect(),
            Configuration::Vector => [mneme_recall::Mode::Vector].into_iter().collect(),
            Configuration::Fused => [mneme_recall::Mode::Lexical, mneme_recall::Mode::Vector]
                .into_iter()
                .collect(),
        }
    }
}

/// One ranked query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ranked {
    /// Document positions in the order recall returned them.
    pub order: Vec<usize>,
    /// `complete`, `incomplete` or `failed`.
    pub status: &'static str,
    /// Why the answer is not complete.
    pub reason: Option<String>,
    /// Wall-clock time of the recall call.
    pub micros: u64,
}

/// Every ranking of one scene, and the time the first recall call spent
/// building the scene's index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answers {
    /// Indexed `[query][configuration]`.
    pub ranked: Vec<Vec<Ranked>>,
    /// Time of an untimed first call that builds the index, so the index is
    /// not charged to whichever query or configuration happens to run first.
    pub index_micros: u64,
}

/// A scratch workspace holding one scene's documents.
pub struct Scene {
    workspace: mneme_store::Workspace,
    scope: mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    documents: usize,
    positions: std::collections::HashMap<mneme_core::RecordId, usize>,
    // Dropped last: the workspace lives in this directory.
    _directory: tempfile::TempDir,
}

impl Scene {
    /// Commit the documents, in order, as source revisions of a new workspace.
    pub fn ingest(documents: &[&str]) -> Result<Self, String> {
        let directory = tempfile::Builder::new()
            .prefix("mneme-benchmark-")
            .tempdir()
            .map_err(|error| format!("cannot create a scratch workspace directory: {error}"))?;
        let mut workspace = mneme_store::Workspace::create(directory.path(), configuration())
            .map_err(|error| format!("cannot create a scratch workspace: {error}"))?;
        let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, SCOPE)
            .map_err(|error| format!("invalid benchmark scope: {error}"))?;
        let mut records = Vec::with_capacity(documents.len());
        let mut blobs = Vec::with_capacity(documents.len());
        let mut positions = std::collections::HashMap::with_capacity(documents.len());
        for (position, text) in documents.iter().enumerate() {
            let record = mneme_core::RecordId::from_bytes(identifier(1, position)?);
            let (draft, blob) = mneme_memory::build_source(
                record,
                mneme_core::RevisionId::from_bytes(identifier(2, position)?),
                &scope,
                mneme_memory::SourceOptions {
                    bytes: text.as_bytes(),
                    media_type: MEDIA_TYPE,
                    entity: None,
                    path_hint: None,
                },
            )
            .map_err(|error| format!("document {position} is not a valid source: {error}"))?;
            records.push(draft);
            blobs.push(blob);
            positions.insert(record, position);
        }
        commit(&mut workspace, &scope, records, blobs)?;
        let revision = workspace
            .current_revision()
            .map_err(|error| format!("cannot read the scene revision: {error}"))?;
        Ok(Scene {
            workspace,
            scope,
            revision,
            documents: documents.len(),
            positions,
            _directory: directory,
        })
    }

    /// Rank every query under every configuration, with one recall service.
    pub fn rank(&mut self, queries: &[&str], configurations: &[Configuration]) -> Answers {
        let request = Template {
            scope: self.scope.clone(),
            revision: self.revision,
            documents: self.documents,
        };
        let positions = &self.positions;
        let mut service = mneme_recall::Service::new(&mut self.workspace);
        let ((), index_micros) = super::measure(|| warm(&mut service, &request, queries));
        let ranked = queries
            .iter()
            .map(|query| {
                configurations
                    .iter()
                    .map(|configuration| {
                        let (answer, micros) =
                            super::measure(|| service.recall(request.build(query, *configuration)));
                        ranked(answer, positions, micros)
                    })
                    .collect()
            })
            .collect();
        Answers {
            ranked,
            index_micros,
        }
    }
}

/// Build the scene's index with an untimed first call.
fn warm(service: &mut mneme_recall::Service<'_>, request: &Template, queries: &[&str]) {
    if let Some(first) = queries.first()
        && service
            .recall(request.build(first, Configuration::Fused))
            .is_err()
    {
        // Only the index is kept; a refusal reappears on the timed call.
    }
}

/// The fixed part of every request of one scene.
struct Template {
    scope: mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    documents: usize,
}

impl Template {
    /// Ask for every document, with the smallest quote and a context budget
    /// that fits them all, so packing never shortens the ranking.
    fn build(&self, query: &str, configuration: Configuration) -> mneme_recall::Request {
        let items = self.documents.max(1);
        let mut request = mneme_recall::Request::lexical(
            ACTOR,
            self.scope.clone(),
            self.revision,
            mneme_core::Timestamp::from_nanos(10_000),
            query,
        );
        request.modes = configuration.modes();
        request.max_items = items;
        request.max_quote_bytes = QUOTE_BYTES;
        request.max_context_bytes = QUOTE_BYTES.saturating_mul(items);
        request.max_time_ms = TIME_LIMIT_MS;
        request
    }
}

fn ranked(
    answer: mneme_recall::Result<mneme_recall::Response>,
    positions: &std::collections::HashMap<mneme_core::RecordId, usize>,
    micros: u64,
) -> Ranked {
    let response = match answer {
        Ok(response) => response,
        Err(error) => {
            return Ranked {
                order: Vec::new(),
                status: "failed",
                reason: Some(error.to_string()),
                micros,
            };
        }
    };
    let mut order = Vec::with_capacity(response.candidates.len());
    let mut seen = std::collections::HashSet::with_capacity(response.candidates.len());
    let mut foreign = 0_usize;
    for candidate in &response.candidates {
        match candidate.source.and_then(|record| positions.get(&record)) {
            Some(position) if candidate.id.starts_with("source:") => {
                if seen.insert(*position) {
                    order.push(*position);
                }
            }
            _ => foreign = foreign.saturating_add(1),
        }
    }
    let reason = incompleteness(&response, foreign);
    Ranked {
        order,
        status: if reason.is_none() {
            "complete"
        } else {
            "incomplete"
        },
        reason,
        micros,
    }
}

/// Why an answer cannot stand as a complete ranking, if it cannot.
fn incompleteness(response: &mneme_recall::Response, foreign: usize) -> Option<String> {
    if response.status != mneme_recall::Execution::Complete {
        return Some(format!(
            "recall answered {}{}",
            response.status.name(),
            response
                .reason
                .as_deref()
                .map(|reason| format!(": {reason}"))
                .unwrap_or_default()
        ));
    }
    if let Some(report) = response
        .modes
        .iter()
        .find(|report| !report.coverage.complete)
    {
        return Some(format!(
            "{} index coverage incomplete: {} indexed, {} skipped",
            report.mode.name(),
            report.coverage.documents_indexed,
            report.coverage.documents_skipped
        ));
    }
    if !response.omissions.is_empty() {
        return Some(format!(
            "{} ranked candidates were omitted while packing",
            response.omissions.len()
        ));
    }
    if foreign > 0 {
        return Some(format!(
            "{foreign} candidates did not resolve to a scene document"
        ));
    }
    None
}

fn commit(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    records: Vec<mneme_store::RecordDraft>,
    blobs: Vec<mneme_store::SourceBlobDraft>,
) -> Result<(), String> {
    let base = workspace
        .current_revision()
        .map_err(|error| format!("cannot read the genesis revision: {error}"))?;
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: ACTOR.to_owned(),
            scope: scope.clone(),
            idempotency_key: "benchmark-corpus".to_owned(),
            records,
            source_blobs: blobs,
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map(|_| ())
        .map_err(|error| format!("cannot commit the scene documents: {error}"))
}

fn configuration() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::FixedClock::new(
            mneme_core::Timestamp::from_nanos(1_000),
        )),
        Box::new(mneme_store::NoFaults),
    )
}

/// A 16-byte identifier: a kind byte, then the position, big-endian.
fn identifier(kind: u8, position: usize) -> Result<[u8; 16], String> {
    let mut bytes = [0_u8; 16];
    bytes[0] = kind;
    let position = u64::try_from(position)
        .map_err(|_| format!("document position {position} does not fit an identifier"))?;
    bytes[8..].copy_from_slice(&position.to_be_bytes());
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rankings_resolve_to_document_positions() {
        let documents = [
            "the kettle is in the garage",
            "my sister moved to Lisbon in May",
            "nothing relevant here",
        ];
        let mut scene = Scene::ingest(&documents).expect("scene");
        let ranked = scene
            .rank(
                &["where did my sister move", "kettle garage"],
                &[Configuration::Lexical, Configuration::Fused],
            )
            .ranked;
        assert_eq!(ranked.len(), 2);
        let sister = &ranked[0][0];
        assert_eq!(sister.status, "complete", "{:?}", sister.reason);
        assert_eq!(sister.order.first(), Some(&1));
        let kettle = &ranked[1][1];
        assert_eq!(kettle.status, "complete", "{:?}", kettle.reason);
        assert_eq!(kettle.order.first(), Some(&0));
    }

    #[test]
    fn a_refused_query_is_a_failed_ranking() {
        let mut scene = Scene::ingest(&["a document"]).expect("scene");
        let over_ceiling = usize::try_from(mneme_recall::HARD_MAX_QUERY_BYTES)
            .expect("hard ceiling fits usize")
            + 1;
        let oversized = "q".repeat(over_ceiling);
        let ranked = scene
            .rank(&[oversized.as_str()], &[Configuration::Lexical])
            .ranked;
        assert_eq!(ranked[0][0].status, "failed");
        assert!(ranked[0][0].order.is_empty());
        assert!(ranked[0][0].reason.is_some());
    }

    #[test]
    fn a_long_query_within_the_hard_ceiling_is_budgeted_and_completes() {
        let mut scene = Scene::ingest(&["a document about garages"]).expect("scene");
        let long_query = "garage ".repeat(800);
        assert!(long_query.len() > 4_096);
        assert!(
            u64::try_from(long_query.len()).expect("fits u64")
                <= mneme_recall::HARD_MAX_QUERY_BYTES
        );
        let ranked = scene
            .rank(&[long_query.as_str()], &[Configuration::Lexical])
            .ranked;
        assert_eq!(ranked[0][0].status, "complete", "{:?}", ranked[0][0].reason);
        assert_eq!(ranked[0][0].order.first(), Some(&0));
    }
}

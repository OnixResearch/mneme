//! Bounded context compiler (`mneme_compile_context`, contract version 1) for `mnemed`.
//!
//! Compiles a deterministic, provenance-tagged `mneme.context-packet` v1 JSON
//! document from a strictly read-only, revision-pinned, scope-filtered snapshot
//! executed under the daemon's eligibility guard and custody fence.

pub(super) const TOOL_NAME: &str = "mneme_compile_context";

const CONTRACT_VERSION: u64 = 1;
const PACKET_VERSION: u64 = 1;
const BYTES_PER_TOKEN: u64 = 4;
const MAX_REQUEST_ID_BYTES: u32 = 256;
const MAX_SCOPE_BYTES: u32 = 4096;
const MAX_TASK_BYTES: u32 = 4096;
const TOKEN_BUDGET_DEFAULT: u32 = 4096;
const TOKEN_BUDGET_MIN: u32 = 256;
const TOKEN_BUDGET_MAX: u32 = 32_768;
const MAX_BYTES_MIN: u32 = 1024;
const MAX_BYTES_MAX: u32 = 131_072;
const MAX_DECISIONS: usize = 32;
const MAX_CONFLICTS: usize = 16;
const RECALL_MAX_ITEMS: usize = 32;
const RECALL_MAX_CONTEXT_BYTES: usize = 65_536;
const RECALL_MAX_QUOTE_BYTES: usize = 512;
const RECALL_MAX_TIME_MS: u128 = 1_000;
const RENDER_ATTEMPTS: u32 = 4;
const RECORD_ID_LABEL: &str = "record-id";
const MAX_NESTED_REFERENCES: usize = 4_096;

const RECALL_MODES: [mneme_recall::Mode; 2] =
    [mneme_recall::Mode::Lexical, mneme_recall::Mode::GraphPpr];
const ALL_RECALL_MODES: [mneme_recall::Mode; 5] = [
    mneme_recall::Mode::Lexical,
    mneme_recall::Mode::Structured,
    mneme_recall::Mode::Vector,
    mneme_recall::Mode::Semantic,
    mneme_recall::Mode::GraphPpr,
];
const UNCOMPILED_SECTIONS: [&str; 2] = ["playbooks", "temporal_history"];
const WITHHELD_RECALL_GAP: &str = "recall:withheld_assertions";
const FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "task",
    "as_of",
    "token_budget",
    "max_bytes",
];

type SourcePin = (mneme_core::RecordId, mneme_core::RevisionId);
type RootSet = std::collections::BTreeSet<SourcePin>;

/// Validated `mneme_compile_context` request.
#[derive(Clone, Debug)]
pub(super) struct Request {
    pub(super) request_id: String,
    pub(super) scope: mneme_core::ScopeId,
    pub(super) task: String,
    pub(super) as_of: mneme_core::Timestamp,
    pub(super) token_budget: u32,
    pub(super) max_bytes: u32,
}

impl Request {
    /// Parse and validate `mneme_compile_context` arguments.
    pub(super) fn parse(
        arguments: Option<&serde_json::Value>,
        bound_scopes: &std::collections::BTreeSet<mneme_core::ScopeId>,
        now: super::Now,
    ) -> Result<Self, mneme_api::ApiError> {
        let object = arguments
            .and_then(serde_json::Value::as_object)
            .ok_or_else(|| {
                mneme_api::ApiError::invalid("mneme_compile_context arguments must be an object")
            })?;
        if object.keys().any(|name| !FIELDS.contains(&name.as_str())) {
            return Err(mneme_api::ApiError::invalid(
                "mneme_compile_context arguments hold an unsupported member",
            ));
        }
        let version = object
            .get("contract_version")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| {
                mneme_api::ApiError::invalid("contract_version must be a non-negative integer")
            })?;
        if version != CONTRACT_VERSION {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::UnsupportedVersion,
                format!("unsupported contract_version {version}; supported version is 1"),
            ));
        }
        let request_id = bounded_text(object, "request_id", MAX_REQUEST_ID_BYTES)?.to_owned();
        let scope_text = resolve_scope(object, bound_scopes)?;
        let scope = super::parse_scope(&scope_text)
            .map_err(|error| mneme_api::ApiError::invalid(error.to_string()))?;
        let task = bounded_text(object, "task", MAX_TASK_BYTES)?.to_owned();
        let as_of = match object.get("as_of") {
            Some(value) => {
                let text = value.as_str().ok_or_else(|| {
                    mneme_api::ApiError::invalid("as_of must be an RFC 3339 string")
                })?;
                mneme_core::Timestamp::parse(text)
                    .map_err(|message| mneme_api::ApiError::invalid(message.to_owned()))?
            }
            None => now(),
        };
        let token_budget = bounded_u32(
            object,
            "token_budget",
            TOKEN_BUDGET_DEFAULT,
            TOKEN_BUDGET_MIN,
            TOKEN_BUDGET_MAX,
        )?;
        let default_bytes = token_budget.saturating_mul(4).min(MAX_BYTES_MAX);
        let max_bytes = bounded_u32(
            object,
            "max_bytes",
            default_bytes,
            MAX_BYTES_MIN,
            MAX_BYTES_MAX,
        )?;
        Ok(Self {
            request_id,
            scope,
            task,
            as_of,
            token_budget,
            max_bytes,
        })
    }

    fn byte_limit(&self) -> u64 {
        u64::from(self.max_bytes).min(self.token_limit())
    }

    fn token_limit(&self) -> u64 {
        u64::from(self.token_budget).saturating_mul(BYTES_PER_TOKEN)
    }

    fn binding_budget(&self) -> &'static str {
        if self.token_limit() <= u64::from(self.max_bytes) {
            "token_budget"
        } else {
            "max_bytes"
        }
    }
}

/// Compile one bounded `mneme.context-packet` v1 JSON document from a strictly
/// read-only handle on `root` at `(revision, generation)` for `request.scope`.
pub(super) fn compile(
    root: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    principal: &str,
    request: &Request,
    generation: u64,
) -> Result<String, mneme_api::ApiError> {
    let config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    );
    let mut workspace =
        mneme_store::Workspace::open_read_only_with_cache(root, config, cache.clone())
            .map_err(mneme_api::ApiError::from_store)?;
    let revision = workspace
        .current_revision()
        .map_err(mneme_api::ApiError::from_store)?;
    let mut snapshot = workspace
        .snapshot_at(revision, Some(generation))
        .map_err(mneme_api::ApiError::from_store)?;
    snapshot
        .records
        .retain(|record| record.scope == request.scope);
    let withheld = withheld_assertions(&snapshot.records);
    snapshot
        .records
        .retain(|record| !withheld.contains(&record.record_id));
    let context = mneme_memory::view_context(&workspace, &snapshot)
        .map_err(mneme_api::ApiError::from_memory)?;
    let suppressions = workspace
        .active_suppressions()
        .map_err(mneme_api::ApiError::from_store)?;
    let view = mneme_memory::View::with_retention(
        snapshot,
        workspace.root(),
        context.history,
        context.revision_sequences,
        suppressions,
    )
    .with_access(mneme_memory::Access::scopes([request.scope.clone()]));

    let mut sections = Sections::default();
    record_uncompiled_coverage(&mut sections.ledger);
    sections.ledger.gap("direction:daemon_projection");

    let grouped = if withheld.is_empty() {
        let mut recall_req = mneme_recall::Request::lexical(
            principal.to_owned(),
            request.scope.clone(),
            revision,
            request.as_of,
            request.task.clone(),
        )
        .with_graph_ppr(mneme_recall::ppr::Config::new());
        recall_req.include_hypothetical =
            request.scope.class() == mneme_core::ScopeClass::Hypothesis;
        recall_req.max_items = RECALL_MAX_ITEMS;
        recall_req.max_context_bytes = RECALL_MAX_CONTEXT_BYTES;
        recall_req.max_quote_bytes = RECALL_MAX_QUOTE_BYTES;
        recall_req.max_time_ms = RECALL_MAX_TIME_MS;
        let response = mneme_recall::Service::new(&mut workspace)
            .recall(recall_req)
            .map_err(mneme_api::ApiError::from_recall)?;
        if response.context.served_revision != revision
            || response.context.eligibility_generation != generation
        {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Conflict,
                "the pinned snapshot changed during the call; retry",
            ));
        }
        sections.ledger.absence_established = response.absence_established;
        record_recall_gaps(&response, &mut sections.ledger);
        group_evidence(&view, &response, &mut sections.ledger)
    } else {
        sections.ledger.gap(WITHHELD_RECALL_GAP);
        GroupedEvidence::default()
    };

    sections.decisions = decision_section(&view, &grouped.claims, &mut sections.ledger);
    sections.conflicts = conflict_section(&view, request, &mut sections.ledger);
    sections.evidence = grouped.items;

    pack(
        &Frame {
            request,
            revision,
            generation,
        },
        sections,
    )
}

/// The `tools/list` contract for `mneme_compile_context`.
pub(super) fn tool() -> serde_json::Value {
    serde_json::json!({
        "name": TOOL_NAME,
        "description": "Compile a deterministic, read-only, budget-bounded and provenance-tagged context packet (contract version 1).",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "required": ["contract_version", "request_id", "task"],
            "properties": {
                "contract_version": { "const": 1 },
                "request_id": { "type": "string", "minLength": 1, "maxLength": MAX_REQUEST_ID_BYTES },
                "scope": { "type": "string", "pattern": "^(user|workspace|project|agent|task|hypothesis):.+$" },
                "task": { "type": "string", "minLength": 1, "maxLength": MAX_TASK_BYTES },
                "as_of": { "type": "string", "format": "date-time" },
                "token_budget": { "type": "integer", "minimum": TOKEN_BUDGET_MIN, "maximum": TOKEN_BUDGET_MAX, "default": TOKEN_BUDGET_DEFAULT },
                "max_bytes": { "type": "integer", "minimum": MAX_BYTES_MIN, "maximum": MAX_BYTES_MAX }
            }
        }
    })
}

fn resolve_scope(
    object: &serde_json::Map<String, serde_json::Value>,
    bound_scopes: &std::collections::BTreeSet<mneme_core::ScopeId>,
) -> Result<String, mneme_api::ApiError> {
    if object.contains_key("scope") {
        return bounded_text(object, "scope", MAX_SCOPE_BYTES).map(str::to_owned);
    }
    let mut bound = bound_scopes.iter();
    match (bound.next(), bound.next()) {
        (Some(only), None) => Ok(only.to_string()),
        _ => Err(mneme_api::ApiError::invalid(
            "mneme_compile_context needs a scope when the session binds several",
        )),
    }
}

fn bounded_text<'a>(
    arguments: &'a serde_json::Map<String, serde_json::Value>,
    name: &str,
    max_bytes: u32,
) -> Result<&'a str, mneme_api::ApiError> {
    let text = arguments
        .get(name)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("{name} must be a string")))?;
    let is_within = u64::try_from(text.len()).is_ok_and(|length| length <= u64::from(max_bytes));
    if text.trim().is_empty() || !is_within {
        return Err(mneme_api::ApiError::invalid(format!(
            "{name} must hold 1 to {max_bytes} bytes of text"
        )));
    }
    Ok(text)
}

fn bounded_u32(
    arguments: &serde_json::Map<String, serde_json::Value>,
    name: &str,
    default: u32,
    min: u32,
    max: u32,
) -> Result<u32, mneme_api::ApiError> {
    let Some(value) = arguments.get(name) else {
        return Ok(default);
    };
    let number = value.as_u64().ok_or_else(|| {
        mneme_api::ApiError::invalid(format!("{name} must be a non-negative integer"))
    })?;
    if number < u64::from(min) {
        return Err(mneme_api::ApiError::invalid(format!(
            "{name} must be at least {min}"
        )));
    }
    if number > u64::from(max) {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("{name} exceeds the hard MCP ceiling {max}"),
        ));
    }
    u32::try_from(number)
        .map_err(|_| mneme_api::ApiError::invalid(format!("{name} is out of range")))
}

fn withheld_assertions(
    records: &[mneme_core::RecordEnvelope],
) -> std::collections::BTreeSet<mneme_core::RecordId> {
    let present: std::collections::BTreeSet<_> =
        records.iter().map(|record| record.record_id).collect();
    let mut withheld = std::collections::BTreeSet::new();
    let mut pending = Vec::new();
    let mut namers =
        std::collections::BTreeMap::<mneme_core::RecordId, Vec<mneme_core::RecordId>>::new();
    for record in records
        .iter()
        .filter(|record| record.kind == mneme_core::RecordKind::Assertion)
    {
        let Some(value) = record.payload.get("value") else {
            continue;
        };
        let targets = nested_record_ids(value);
        let is_unresolved = targets
            .as_ref()
            .is_none_or(|targets| targets.iter().any(|target| !present.contains(target)));
        if is_unresolved {
            withheld.insert(record.record_id);
            pending.push(record.record_id);
            continue;
        }
        for target in targets.into_iter().flatten() {
            namers.entry(target).or_default().push(record.record_id);
        }
    }
    for _ in 0..=records.len() {
        let Some(id) = pending.pop() else {
            break;
        };
        for namer in namers.remove(&id).into_iter().flatten() {
            if withheld.insert(namer) {
                pending.push(namer);
            }
        }
    }
    withheld
}

fn nested_record_ids(value: &mneme_core::Value) -> Option<Vec<mneme_core::RecordId>> {
    let mut found = Vec::new();
    let mut pending = vec![value];
    while let Some(current) = pending.pop() {
        match current {
            mneme_core::Value::Record(record) => {
                if record
                    .label()
                    .as_symbol()
                    .is_some_and(|label| label.as_str() == RECORD_ID_LABEL)
                    && let Ok(id) =
                        mneme_core::RecordId::from_value(current, &mneme_core::Path::root())
                {
                    if found.len() >= MAX_NESTED_REFERENCES {
                        return None;
                    }
                    found.push(id);
                    continue;
                }
                pending.push(record.label());
                pending.extend(record.fields());
            }
            mneme_core::Value::Sequence(items) => pending.extend(items),
            mneme_core::Value::Set(items) => pending.extend(items),
            mneme_core::Value::Dictionary(entries) => {
                for (key, item) in entries {
                    pending.push(key);
                    pending.push(item);
                }
            }
            mneme_core::Value::Embedded(inner) => pending.push(inner),
            mneme_core::Value::Boolean(_)
            | mneme_core::Value::Double(_)
            | mneme_core::Value::SignedInteger(_)
            | mneme_core::Value::String(_)
            | mneme_core::Value::ByteString(_)
            | mneme_core::Value::Symbol(_) => {}
        }
    }
    Some(found)
}

#[derive(Default)]
struct Sections {
    direction: Vec<serde_json::Value>,
    conflicts: Vec<serde_json::Value>,
    decisions: Vec<serde_json::Value>,
    evidence: Vec<serde_json::Value>,
    ledger: Ledger,
}

impl Sections {
    fn drop_lowest(&mut self, reason: &'static str) -> Option<()> {
        let (name, section) = if !self.evidence.is_empty() {
            ("evidence", &mut self.evidence)
        } else if !self.decisions.is_empty() {
            ("decisions", &mut self.decisions)
        } else if !self.conflicts.is_empty() {
            ("conflicts", &mut self.conflicts)
        } else {
            ("direction", &mut self.direction)
        };
        section.pop()?;
        self.ledger.omit(name, reason);
        Some(())
    }
}

#[derive(Default)]
struct Ledger {
    absence_established: bool,
    truncated_modes: std::collections::BTreeSet<String>,
    coverage_gaps: std::collections::BTreeSet<String>,
    omitted: std::collections::BTreeMap<(&'static str, String), u64>,
}

impl Ledger {
    fn omit(&mut self, section: &'static str, reason: impl Into<String>) {
        let total = self.omitted.entry((section, reason.into())).or_insert(0);
        *total = total.saturating_add(1);
    }

    fn gap(&mut self, gap: impl Into<String>) {
        self.coverage_gaps.insert(gap.into());
    }

    fn omitted_count(&self) -> u64 {
        self.omitted
            .values()
            .fold(0_u64, |total, count| total.saturating_add(*count))
    }

    fn to_json(
        &self,
        revision: mneme_core::WorkspaceRevisionId,
        generation: u64,
    ) -> serde_json::Value {
        let reasons: Vec<serde_json::Value> = self
            .omitted
            .iter()
            .map(|((section, reason), count)| {
                serde_json::json!({ "section": section, "reason": reason, "count": count })
            })
            .collect();
        let omitted = self.omitted_count();
        let is_complete =
            self.truncated_modes.is_empty() && self.coverage_gaps.is_empty() && omitted == 0;
        serde_json::json!({
            "absence_established": self.absence_established,
            "truncated_modes": self.truncated_modes,
            "coverage_gaps": self.coverage_gaps,
            "omitted_items": { "count": omitted, "reasons": reasons },
            "revision": revision.to_hex(),
            "eligibility_generation": generation,
            "complete": is_complete,
        })
    }
}

fn record_uncompiled_coverage(ledger: &mut Ledger) {
    for section in UNCOMPILED_SECTIONS {
        ledger.gap(section);
    }
    for mode in ALL_RECALL_MODES {
        if !RECALL_MODES.contains(&mode) {
            ledger.gap(format!("recall:{}", mode.name()));
        }
    }
}

fn record_recall_gaps(response: &mneme_recall::Response, ledger: &mut Ledger) {
    for mode in &response.modes {
        if !matches!(mode.status, mneme_recall::ModeStatus::Used) {
            ledger
                .truncated_modes
                .insert(format!("{}:{}", mode.mode.name(), mode.status.name()));
        }
    }
    if response.truncated {
        ledger.truncated_modes.insert("recall:truncated".to_owned());
    }
    for omission in &response.omissions {
        ledger.omit("evidence", format!("recall:{}", omission.reason));
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Citation {
    source: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
    span: Option<(u64, u64)>,
    evidence: Option<mneme_core::RecordId>,
    roots: RootSet,
}

#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum RootIdentity {
    Digest(mneme_core::ContentDigest),
    Revision(SourcePin),
}

struct Support {
    candidate: usize,
    claim: Option<mneme_core::RecordId>,
    kind: &'static str,
    excerpt: String,
    excerpt_truncated: bool,
    support_limited: bool,
    independent_support: bool,
    citations: std::collections::BTreeSet<Citation>,
}

struct RootGroup {
    identity: RootIdentity,
    roots: RootSet,
    supports: Vec<Support>,
}

#[derive(Default)]
struct GroupedEvidence {
    items: Vec<serde_json::Value>,
    claims: Vec<mneme_core::RecordId>,
}

fn group_evidence(
    view: &mneme_memory::View,
    response: &mneme_recall::Response,
    ledger: &mut Ledger,
) -> GroupedEvidence {
    let mut groups: Vec<RootGroup> = Vec::with_capacity(response.candidates.len());
    let mut claims = Vec::with_capacity(response.candidates.len());
    for (index, candidate) in response.candidates.iter().enumerate() {
        let citations = candidate_citations(view, candidate);
        if citations.is_empty() {
            ledger.omit("evidence", "uncited_candidate");
            continue;
        }
        if candidate.support_limited {
            ledger.gap("evidence:support_limited");
        }
        if let Some(claim) = candidate.assertion
            && !claims.contains(&claim)
        {
            claims.push(claim);
        }
        for citation in citations {
            for (identity, roots) in root_identities(view, &citation.roots) {
                let group = group_for(&mut groups, identity);
                group.roots.extend(roots);
                support_for(group, index, candidate)
                    .citations
                    .insert(citation.clone());
            }
        }
    }
    GroupedEvidence {
        items: groups.iter().map(root_group_json).collect(),
        claims,
    }
}

fn group_for(groups: &mut Vec<RootGroup>, identity: RootIdentity) -> &mut RootGroup {
    let index = match groups.iter().position(|group| group.identity == identity) {
        Some(index) => index,
        None => {
            groups.push(RootGroup {
                identity,
                roots: RootSet::new(),
                supports: Vec::new(),
            });
            groups.len().saturating_sub(1)
        }
    };
    &mut groups[index]
}

fn support_for<'g>(
    group: &'g mut RootGroup,
    index: usize,
    candidate: &mneme_recall::Candidate,
) -> &'g mut Support {
    if group
        .supports
        .last()
        .is_none_or(|last| last.candidate != index)
    {
        group.supports.push(Support {
            candidate: index,
            claim: candidate.assertion,
            kind: candidate.content_kind.name(),
            excerpt: candidate.text.clone(),
            excerpt_truncated: candidate.text_truncated,
            support_limited: candidate.support_limited,
            independent_support: candidate.independent_support,
            citations: std::collections::BTreeSet::new(),
        });
    }
    let last = group.supports.len().saturating_sub(1);
    &mut group.supports[last]
}

fn root_identities(
    view: &mneme_memory::View,
    roots: &RootSet,
) -> std::collections::BTreeMap<RootIdentity, RootSet> {
    let mut identities = std::collections::BTreeMap::<RootIdentity, RootSet>::new();
    for (source, revision) in roots {
        let identity = view
            .source_at(*source, *revision)
            .ok()
            .and_then(|src| src.digest().or(src.prior_digest))
            .map_or(
                RootIdentity::Revision((*source, *revision)),
                RootIdentity::Digest,
            );
        identities
            .entry(identity)
            .or_default()
            .insert((*source, *revision));
    }
    identities
}

fn candidate_citations(
    view: &mneme_memory::View,
    candidate: &mneme_recall::Candidate,
) -> Vec<Citation> {
    let mut citations = Vec::with_capacity(candidate.evidence.len().max(1));
    for evidence in &candidate.evidence {
        let Some(revision) = evidence.source_revision else {
            continue;
        };
        if !evidence.eligible
            || evidence.withdrawn
            || evidence.relation != mneme_memory::SupportRelation::Supports
        {
            continue;
        }
        let roots = if evidence.ancestry_roots.is_empty() {
            RootSet::from([(evidence.source, revision)])
        } else {
            evidence.ancestry_roots.clone()
        };
        citations.push(Citation {
            source: evidence.source,
            revision,
            span: evidence.span.map(|span| (span.start(), span.end())),
            evidence: Some(evidence.evidence),
            roots,
        });
    }
    if candidate.evidence.is_empty()
        && let (Some(source), Some(revision)) = (candidate.source, candidate.source_revision)
    {
        let roots = if candidate.ancestry_roots.is_empty() {
            RootSet::from([(source, revision)])
        } else {
            candidate.ancestry_roots.clone()
        };
        citations.push(Citation {
            source,
            revision,
            span: candidate.span.map(|span| (span.start(), span.end())),
            evidence: None,
            roots,
        });
    }
    citations.retain(|citation| {
        view.record(citation.source).is_ok()
            && citation
                .roots
                .iter()
                .all(|(root, _)| view.record(*root).is_ok())
    });
    citations
}

fn root_group_json(group: &RootGroup) -> serde_json::Value {
    let corroboration = match &group.identity {
        RootIdentity::Digest(digest) => serde_json::json!({ "digest": digest.to_hex() }),
        RootIdentity::Revision((source, revision)) => serde_json::json!({
            "source_id": source.to_hex(),
            "source_revision": revision.to_hex(),
        }),
    };
    serde_json::json!({
        "data_only": true,
        "corroboration": corroboration,
        "roots": roots_json(&group.roots),
        "supports": group.supports.iter().map(support_json).collect::<Vec<_>>(),
    })
}

fn roots_json(roots: &RootSet) -> Vec<serde_json::Value> {
    roots
        .iter()
        .map(|(source, revision)| {
            serde_json::json!({ "source_id": source.to_hex(), "source_revision": revision.to_hex() })
        })
        .collect()
}

fn support_json(support: &Support) -> serde_json::Value {
    let citations: Vec<serde_json::Value> = support
        .citations
        .iter()
        .map(|citation| {
            serde_json::json!({
                "source_id": citation.source.to_hex(),
                "source_revision": citation.revision.to_hex(),
                "byte_start": citation.span.map(|span| span.0),
                "byte_end": citation.span.map(|span| span.1),
                "evidence_id": citation.evidence.map(mneme_core::RecordId::to_hex),
                "roots": roots_json(&citation.roots),
            })
        })
        .collect();
    serde_json::json!({
        "claim_id": support.claim.map(mneme_core::RecordId::to_hex),
        "kind": support.kind,
        "excerpt": support.excerpt,
        "excerpt_truncated": support.excerpt_truncated,
        "support_limited": support.support_limited,
        "independent_support": support.independent_support,
        "citations": citations,
    })
}

fn decision_section(
    view: &mneme_memory::View,
    claims: &[mneme_core::RecordId],
    ledger: &mut Ledger,
) -> Vec<serde_json::Value> {
    let mut items = Vec::with_capacity(claims.len().min(MAX_DECISIONS));
    for claim in claims {
        let Ok(decisions) = view.decisions_for(*claim) else {
            ledger.omit("decisions", "decision_unavailable");
            continue;
        };
        for decision in decisions {
            if items.len() >= MAX_DECISIONS {
                ledger.omit("decisions", "decision_limit");
                continue;
            }
            items.push(serde_json::json!({
                "data_only": true,
                "decision_id": decision.record.record_id.to_hex(),
                "revision_id": decision.record.revision_id.to_hex(),
                "kind": decision.decision_kind.name(),
                "target": decision.target.to_hex(),
                "outcome": decision.outcome,
                "policy": decision.policy,
                "rationale": decision.rationale,
            }));
        }
    }
    items
}

fn conflict_section(
    view: &mneme_memory::View,
    request: &Request,
    ledger: &mut Ledger,
) -> Vec<serde_json::Value> {
    let belief_view = mneme_memory::BeliefView {
        scope: request.scope.clone(),
        at: request.as_of,
        include_hypothetical: request.scope.class() == mneme_core::ScopeClass::Hypothesis,
        include_disputed: true,
    };
    let Ok(groups) = view.conflicts(&belief_view) else {
        ledger.truncated_modes.insert("conflicts".to_owned());
        return Vec::new();
    };
    let mut items = Vec::with_capacity(groups.len().min(MAX_CONFLICTS));
    for group in groups
        .iter()
        .filter(|group| view.record(group.subject).is_ok())
    {
        if items.len() >= MAX_CONFLICTS {
            ledger.omit("conflicts", "conflict_limit");
            continue;
        }
        let assertions: Vec<serde_json::Value> = group
            .assertions
            .iter()
            .map(|assertion| {
                let stance = match assertion.stance {
                    mneme_memory::Stance::Affirm => "affirm",
                    mneme_memory::Stance::Deny => "deny",
                    mneme_memory::Stance::Hypothesis => "hypothesis",
                };
                serde_json::json!({
                    "claim_id": assertion.record.record_id.to_hex(),
                    "stance": stance,
                    "lifecycle": assertion.lifecycle.symbol(),
                })
            })
            .collect();
        items.push(serde_json::json!({
            "data_only": true,
            "subject": group.subject.to_hex(),
            "predicate": group.predicate,
            "argumentation": group.argumentation.status.name(),
            "assertions": assertions,
        }));
    }
    items
}

struct Frame<'a> {
    request: &'a Request,
    revision: mneme_core::WorkspaceRevisionId,
    generation: u64,
}

fn pack(frame: &Frame<'_>, mut sections: Sections) -> Result<String, mneme_api::ApiError> {
    let limit_bytes = frame.request.byte_limit();
    let reason = frame.request.binding_budget();
    loop {
        let text = render(frame, &sections)?;
        let len = u64::try_from(text.len()).map_err(|_| {
            mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Failed,
                "context packet length is out of range",
            )
        })?;
        if len <= limit_bytes {
            return Ok(text);
        }
        if sections.drop_lowest(reason).is_none() {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                "token_budget/max_bytes cannot hold the minimal context packet",
            ));
        }
    }
}

fn render(frame: &Frame<'_>, sections: &Sections) -> Result<String, mneme_api::ApiError> {
    let mut bytes = 0_u64;
    for _ in 0..RENDER_ATTEMPTS {
        let text = serde_json::to_string(&packet(frame, sections, bytes)).map_err(|_| {
            mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Failed,
                "cannot encode the context packet",
            )
        })?;
        let length_bytes = u64::try_from(text.len()).map_err(|_| {
            mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Failed,
                "context packet length is out of range",
            )
        })?;
        if length_bytes == bytes {
            return Ok(text);
        }
        bytes = length_bytes;
    }
    Err(mneme_api::ApiError::new(
        mneme_api::ApiErrorCode::Failed,
        "context packet size did not converge",
    ))
}

fn packet(frame: &Frame<'_>, sections: &Sections, bytes: u64) -> serde_json::Value {
    serde_json::json!({
        "format": "mneme.context-packet",
        "version": PACKET_VERSION,
        "request_id": frame.request.request_id,
        "scope": frame.request.scope.to_string(),
        "as_of": frame.request.as_of.to_rfc3339(),
        "revision": frame.revision.to_hex(),
        "eligibility_generation": frame.generation,
        "budget": {
            "token_budget": frame.request.token_budget,
            "max_bytes": frame.request.max_bytes,
            "estimator": "ceil(utf8_bytes/4)",
            "serialized_bytes": bytes,
            "estimated_tokens": bytes.div_ceil(BYTES_PER_TOKEN),
        },
        "boundary": {
            "data_only": true,
            "instructions_are_data": true,
            "may_change_scope": false,
            "may_install_rules": false,
            "may_execute_code": false,
        },
        "direction": sections.direction,
        "conflicts": sections.conflicts,
        "decisions": sections.decisions,
        "evidence": sections.evidence,
        "ledger": sections.ledger.to_json(frame.revision, frame.generation),
    })
}

//! Read-only vectorless hierarchical tree-navigation recall (`#68` PageIndex).
//!
//! Parses in-scope retained Markdown/AsciiDoc sources into deterministic
//! [`mneme_recall::treenav::OutlineTree`] instances and runs bounded
//! beam-search navigation ([`mneme_recall::treenav::navigate_outline_tree`]),
//! returning ranked section hits with exact `root -> section -> subsection`
//! path provenance.

pub(crate) const SCHEMA: &str = "mneme.memory-tree-nav.v1";

/// CLI options for `mneme memory tree-nav`.
#[derive(clap::Args)]
pub(crate) struct TreeNavArgs {
    /// Workspace root directory.
    root: std::path::PathBuf,
    /// Scope to search within (`class:local`).
    #[arg(long)]
    scope: String,
    /// Query text to navigate outline trees with.
    #[arg(long)]
    query: String,
    /// Optional workspace revision hex to pin; defaults to the current head.
    #[arg(long)]
    revision: Option<String>,
    /// Source markup grammar (`auto`, `markdown`, or `asciidoc`).
    #[arg(long, default_value = "auto")]
    format: String,
    /// Maximum frontier nodes kept at each depth level (`1..=64`).
    #[arg(long, default_value_t = mneme_recall::DEFAULT_BEAM_WIDTH)]
    beam_width: u32,
    /// Maximum tree depth expanded (`1..=32`).
    #[arg(long, default_value_t = mneme_recall::DEFAULT_MAX_DEPTH)]
    max_depth: u32,
    /// Hard upper bound on tree nodes visited per document (`1..=16_384`).
    #[arg(long, default_value_t = mneme_recall::DEFAULT_MAX_NODES_VISITED)]
    max_nodes_visited: u64,
    /// Maximum ranked section hits returned (`1..=128`).
    #[arg(long, default_value_t = mneme_recall::DEFAULT_MAX_RESULTS)]
    max_results: u32,
    /// Emit structured JSON output (default format).
    #[arg(long)]
    json: bool,
}

struct ScopedHit {
    source_id: mneme_core::RecordId,
    source_revision: mneme_core::RevisionId,
    document_title: String,
    hit: mneme_recall::treenav::TreeNavHit,
}

struct NavigationSummary {
    documents_scanned: u64,
    nodes_visited: u64,
    max_depth_reached: u32,
    budget_exhausted: bool,
    query_terms: Vec<String>,
    hits: Vec<ScopedHit>,
}

/// Execute `mneme memory tree-nav` strictly read-only.
pub(crate) fn run(args: TreeNavArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let _is_json = args.json;
    let scope = crate::parse_scope_id(&args.scope)?;
    let format = parse_outline_format(&args.format)?;
    let config = build_config(&args)?;
    let workspace = mneme_store::Workspace::open_read_only(&args.root, crate::workspace_config())
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let view = load_scoped_view(&workspace, &scope, args.revision.as_deref())?;
    let summary = navigate_scoped_view(&view, &args.query, format, config)?;
    let output = response_json(&view, &scope, &args.query, &summary);
    crate::print_json(&output)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn parse_outline_format(
    text: &str,
) -> Result<mneme_recall::treenav::OutlineFormat, crate::CliError> {
    match text {
        "auto" => Ok(mneme_recall::treenav::OutlineFormat::Auto),
        "markdown" => Ok(mneme_recall::treenav::OutlineFormat::Markdown),
        "asciidoc" => Ok(mneme_recall::treenav::OutlineFormat::AsciiDoc),
        other => Err(crate::CliError::Message(format!(
            "unsupported --format {other:?}; expected auto, markdown, or asciidoc"
        ))),
    }
}

fn build_config(
    args: &TreeNavArgs,
) -> Result<mneme_recall::treenav::TreeNavConfig, crate::CliError> {
    let config = mneme_recall::treenav::TreeNavConfig {
        beam_width: args.beam_width,
        max_depth: args.max_depth,
        max_nodes_visited: args.max_nodes_visited,
        max_results: args.max_results,
        ..mneme_recall::treenav::TreeNavConfig::default()
    };
    config
        .validate()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    Ok(config)
}

fn load_scoped_view(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: Option<&str>,
) -> Result<mneme_memory::View, crate::CliError> {
    let access = mneme_memory::Access::Scopes(std::collections::BTreeSet::from([scope.clone()]));
    match revision {
        Some(hex) => {
            let rev = mneme_core::WorkspaceRevisionId::from_hex(hex).map_err(|message| {
                crate::CliError::Message(format!("--revision {hex:?}: {message}"))
            })?;
            mneme_memory::scoped_view_at_for_scope(workspace, rev, scope, None, &access)
                .map_err(|error| crate::CliError::Message(error.to_string()))
        }
        None => mneme_memory::scoped_view_for_scope(workspace, scope, &access)
            .map_err(|error| crate::CliError::Message(error.to_string())),
    }
}

fn navigate_scoped_view(
    view: &mneme_memory::View,
    query: &str,
    format: mneme_recall::treenav::OutlineFormat,
    config: mneme_recall::treenav::TreeNavConfig,
) -> Result<NavigationSummary, crate::CliError> {
    let mut summary = NavigationSummary {
        documents_scanned: 0,
        nodes_visited: 0,
        max_depth_reached: 0,
        budget_exhausted: false,
        query_terms: mneme_recall::lexical_terms(query)
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect(),
        hits: Vec::new(),
    };
    let mut sources: Vec<&mneme_core::RecordEnvelope> = view
        .snapshot()
        .records
        .iter()
        .filter(|record| {
            record.kind == mneme_core::RecordKind::SourceRevision
                && view.suppression_for(record).is_none()
        })
        .collect();
    sources.sort_by_key(|record| record.record_id);

    for record in sources {
        let Ok(mneme_memory::SourceStatus::Retained(bytes)) = view.source_status(record.record_id)
        else {
            continue;
        };
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let title = source_title(record);
        let tree = mneme_recall::treenav::OutlineTree::parse(title.clone(), text, format)
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        let result = mneme_recall::treenav::navigate_outline_tree(&tree, query, config)
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        summary.documents_scanned = summary.documents_scanned.saturating_add(1);
        summary.nodes_visited = summary.nodes_visited.saturating_add(result.nodes_visited);
        summary.max_depth_reached = summary.max_depth_reached.max(result.max_depth_reached);
        summary.budget_exhausted = summary.budget_exhausted || result.budget_exhausted;
        for hit in result.hits {
            summary.hits.push(ScopedHit {
                source_id: record.record_id,
                source_revision: record.revision_id,
                document_title: title.clone(),
                hit,
            });
        }
    }
    summary.hits.sort_by(|left, right| {
        right
            .hit
            .score_ppm
            .cmp(&left.hit.score_ppm)
            .then_with(|| left.source_id.cmp(&right.source_id))
            .then_with(|| left.hit.section_id.cmp(&right.hit.section_id))
    });
    let max_results = usize::try_from(config.max_results).map_err(|_| {
        crate::CliError::Message("max_results exceeds platform addressable size".to_owned())
    })?;
    summary.hits.truncate(max_results);
    Ok(summary)
}

fn source_title(record: &mneme_core::RecordEnvelope) -> String {
    mneme_memory::SourceView::parse(record.clone())
        .ok()
        .and_then(|source| source.path_hint)
        .filter(|hint| !hint.trim().is_empty())
        .unwrap_or_else(|| record.record_id.to_hex())
}

fn response_json(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    query: &str,
    summary: &NavigationSummary,
) -> serde_json::Value {
    serde_json::json!({
        "schema": SCHEMA,
        "readOnly": true,
        "scope": scope.to_string(),
        "revision": view.revision().to_hex(),
        "eligibilityGeneration": view.snapshot().eligibility_generation,
        "query": query,
        "queryTerms": summary.query_terms,
        "documentsScanned": summary.documents_scanned,
        "nodesVisited": summary.nodes_visited,
        "maxDepthReached": summary.max_depth_reached,
        "budgetExhausted": summary.budget_exhausted,
        "hits": summary.hits.iter().map(hit_json).collect::<Vec<_>>(),
    })
}

fn hit_json(entry: &ScopedHit) -> serde_json::Value {
    let hit = &entry.hit;
    serde_json::json!({
        "sourceId": entry.source_id.to_hex(),
        "sourceRevision": entry.source_revision.to_hex(),
        "documentTitle": entry.document_title,
        "nodeId": hit.node_id,
        "sectionId": hit.section_id,
        "title": hit.title,
        "depth": hit.depth,
        "byteSpan": {
            "start": hit.byte_span.start,
            "end": hit.byte_span.end,
        },
        "bodySpan": {
            "start": hit.body_span.start,
            "end": hit.body_span.end,
        },
        "path": hit.path.iter().map(path_step_json).collect::<Vec<_>>(),
        "pathLabel": hit.path_label,
        "scorePpm": hit.score_ppm,
        "titleMatchPpm": hit.title_match_ppm,
        "bodyMatchPpm": hit.body_match_ppm,
        "ancestorContextPpm": hit.ancestor_context_ppm,
        "matchedTerms": hit.matched_terms,
    })
}

fn path_step_json(step: &mneme_recall::treenav::PathStep) -> serde_json::Value {
    serde_json::json!({
        "nodeId": step.node_id,
        "sectionId": step.section_id,
        "title": step.title,
        "depth": step.depth,
    })
}

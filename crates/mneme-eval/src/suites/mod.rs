//! Suite registry and shared fixture helpers.
#![allow(unknown_lints, module_file_count)] // intentional top-level module layout
// intentional suite module layout

mod api;
mod assistant;
mod attaching;
mod authimport;
mod auxiliary;
mod baselines;
mod blocks;
mod bookmarks;
pub(crate) mod branching;
mod canvas;
mod capabilities;
mod clip;
mod comments;
#[cfg(feature = "desktop-ui")]
mod companion;
mod consolidation;
mod continuation;
mod daily;
mod datalog;
#[cfg(feature = "desktop-ui")]
mod desktop_render;
mod dictation;
mod direction;
mod documents;
mod editor;
pub(crate) mod evaluation;
mod evidence;
mod exchange;
mod exporting;
mod folders;
mod glancing;
mod handwriting;
mod history;
mod images;
mod import;
mod inbox;
mod ink;
#[cfg(feature = "desktop-ui")]
mod keys;
mod lensing;
mod markdown;
pub(crate) mod mediaexchange;
mod mentions;
pub mod metamorphic;
mod modelconsolidation;
mod navigation;
mod plugins;
mod prolog;
pub mod ranking;
#[cfg(feature = "desktop-ui")]
mod reach;
#[cfg(feature = "desktop-ui")]
mod reading;
mod reasoning;
mod recall;
pub(crate) mod recognition;
#[cfg(feature = "desktop-ui")]
mod remembering;
mod rendering;
mod reporting;
mod research;
mod retention;
mod rich;
mod richviews;
pub mod semanticrecall;
mod storage;
mod structured;
mod syncing;
mod tasks;
mod templates;
#[cfg(feature = "desktop-ui")]
mod theming;
mod typedrecords;
pub(crate) mod ui;
pub(crate) mod voicenotes;
mod workspace;

/// Run a branching-scenario contract fixture.
pub use crate::branching::run_file;
/// Run a whisper.cpp tool stand-in for the voice-notes suite.
pub mod work;

pub use crate::standin::{recognize, speech_segments};

/// A registered suite runner.
pub type Executor = fn(
    &std::path::Path,
    &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError>;

/// Registered suites in stable order.
pub const REGISTERED: &[(&str, Executor)] = &[
    ("typed-records/canonical", typedrecords::canonical),
    ("typed-records/evolution", typedrecords::evolution),
    ("typed-records/identity", typedrecords::identity),
    ("typed-records/schema", typedrecords::schema),
    ("typed-records/time", typedrecords::time),
    ("typed-records/transport", typedrecords::transport),
    ("workspace/barriers", workspace::barriers),
    ("workspace/commit", workspace::commit),
    ("workspace/idempotency", workspace::idempotency),
    ("workspace/portable", workspace::backup::run),
    ("workspace/publication", workspace::publication),
    ("workspace/recovery", workspace::recovery),
    ("evidence/sources", evidence::sources),
    ("evidence/lifecycle", evidence::lifecycle),
    ("evidence/time", evidence::time),
    ("evidence/support", evidence::support),
    ("evidence/explanation", evidence::explanation),
    ("authenticated-import/transactions", authimport::execute),
    ("retention/pruning", retention::pruning),
    ("retention/retraction", retention::retraction),
    ("retention/forget", retention::forget),
    ("retention/replay", retention::replay),
    ("retention/contracts", retention::contracts),
    ("documents/import", documents::import),
    ("documents/anchors", documents::anchors),
    ("documents/preview", documents::preview),
    ("documents/conflicts", documents::conflicts),
    ("images/attachments", images::attachments),
    ("consolidation/summary", consolidation::summary),
    ("consolidation/promotion", consolidation::promotion),
    ("consolidation/invalidation", consolidation::invalidation),
    (
        "consolidation/model-extraction",
        modelconsolidation::bounded_model_extraction,
    ),
    ("prolog/bounds", prolog::bounds),
    ("prolog/cancellation", prolog::cancellation),
    ("prolog/proposals", prolog::proposals),
    ("prolog/modes", prolog::modes),
    ("evaluation/harness", evaluation::harness),
    ("evaluation/capture", crate::capture::acceptance),
    ("evaluation/continuation", continuation::execute),
    ("evaluation/branching", branching::execute),
    ("evaluation/baselines", baselines::baselines),
    ("evaluation/reporting", reporting::render),
    ("datalog/rules", datalog::rules),
    ("datalog/completeness", datalog::completeness),
    ("datalog/limits", datalog::limits),
    ("recall/lexical", recall::lexical),
    ("recall/fusion", recall::fusion),
    ("recall/budget", recall::budget),
    ("recall/scope", recall::scope_suite),
    ("recall/ranking", ranking::relevance),
    ("recall/auxiliary", auxiliary::recall),
    (semanticrecall::SUITE_ID, semanticrecall::EXECUTOR),
    ("api/cli", api::cli),
    ("api/mcp", api::mcp),
    ("api/typed-tools", api::typed_tools),
    ("api/errors", api::errors),
    ("direction/context", direction::execute),
    ("ui/snapshot", ui::snapshot),
    ("ui/edit", ui::edit),
    ("ui/draft-custody", ui::draft_custody),
    ("ui/evidence", ui::evidence),
    #[cfg(feature = "desktop-ui")]
    ("ui/render", desktop_render::render),
    ("ui/notes", ui::notes),
    ("ui/note-management", ui::note_management),
    ("ui/vault-index", ui::vault_index),
    ("ui/search", ui::search),
    ("ui/editor", editor::essentials),
    ("ui/bookmarks", bookmarks::run),
    ("ui/canvas", canvas::run),
    #[cfg(feature = "desktop-ui")]
    ("ui/companion", companion::run),
    ("ui/blocks", blocks::run),
    #[cfg(feature = "desktop-ui")]
    ("ui/reading", reading::run),
    ("ui/plugins", plugins::run),
    ("ui/comments", comments::run),
    ("ui/markdown", markdown::notes),
    ("ui/mentions", mentions::run),
    ("ui/folder-vault", folders::vaults),
    ("ui/navigation", navigation::wayfinding),
    ("ui/inbox", inbox::review),
    ("ui/structured", structured::views),
    ("ui/views", richviews::run),
    ("ui/tasks", tasks::run_suite),
    ("ui/sync", syncing::conflicts),
    ("ui/exchange", exchange::run),
    #[cfg(feature = "desktop-ui")]
    ("ui/reach", reach::desktop),
    ("ui/rendered", rendering::parts),
    ("ui/rich", rich::suite),
    ("ui/attach", attaching::files),
    ("ui/export", exporting::exports),
    ("ui/clip", clip::pages),
    ("ui/assist", assistant::run),
    ("ui/history", history::execute),
    ("ui/recognized-text", recognition::execute),
    ("ui/handwriting-pages", handwriting::execute),
    ("ui/voice-notes", voicenotes::execute),
    ("ui/live-dictation", dictation::execute),
    ("ui/media-exchange", mediaexchange::execute),
    ("ui/native-ink", ink::execute),
    ("ui/research", research::execute),
    ("ui/glance", glancing::cards),
    ("ui/import", import::execute),
    #[cfg(feature = "desktop-ui")]
    ("ui/keys", keys::run),
    #[cfg(feature = "desktop-ui")]
    ("ui/remember", remembering::window),
    ("ui/lens", lensing::filters),
    #[cfg(feature = "desktop-ui")]
    ("ui/themes", theming::files),
    ("ui/templates", templates::notes),
    ("ui/daily", daily::notes),
    #[cfg(feature = "desktop-ui")]
    ("ui/visual", desktop_render::visual),
    ("ui/launcher", ui::launcher),
    ("metamorphic/recall", metamorphic::recall_suite),
    ("metamorphic/datalog", metamorphic::datalog_suite),
    ("metamorphic/code-index", metamorphic::code_index_suite),
    ("storage/integrity", storage::integrity),
    ("storage/compression", storage::compression),
    ("storage/projection", storage::projection),
    ("datalog/free-join", reasoning::free_join),
    ("datalog/provenance", reasoning::provenance),
    ("datalog/ivm", reasoning::ivm),
    ("datalog/federation", reasoning::federation),
    ("sync/p2p", capabilities::sync_p2p),
    ("code/indexing", capabilities::code_indexing),
    ("ingest/acquisition", capabilities::ingest_acquisition),
    ("workspace/miner", capabilities::miner_contract),
    ("memory/global-workspace", capabilities::global_workspace),
    ("ui/cluster-graph", capabilities::cluster_graph),
];

/// Suites that require the optional `desktop-ui` feature (`mneme-desktop` + `iced`).
pub const DESKTOP_UI_SUITES: &[&str] = &[
    "ui/render",
    "ui/visual",
    "ui/reach",
    "ui/remember",
    "ui/themes",
    "ui/keys",
    "ui/companion",
    "ui/reading",
];

/// Find a runner by suite id.
pub(crate) fn runner_for(suite: &str) -> Option<Executor> {
    REGISTERED
        .iter()
        .find(|(id, _)| *id == suite)
        .map(|(_, runner)| *runner)
}

/// Load and validate one fixture file.
pub(crate) fn load_cases(
    path: &std::path::Path,
    suite: &str,
) -> Result<Vec<crate::cases::Case>, crate::HarnessError> {
    let text = std::fs::read_to_string(path).map_err(|error| crate::HarnessError::Io {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;
    let file: crate::cases::FixtureFile =
        serde_json::from_str(&text).map_err(|error| crate::HarnessError::Json {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
    file.validate(suite)
        .map_err(|message| crate::HarnessError::Fixture {
            path: path.to_path_buf(),
            message,
        })?;
    Ok(file.cases)
}

/// Decode one tagged JSON value from a fixture.
pub(crate) fn decode_tagged(json: &serde_json::Value) -> Result<mneme_core::Value, String> {
    mneme_core::decode_value(json, &mneme_core::Path::root())
        .map_err(|diagnostic| render(&[diagnostic]))
}

/// Decode one tagged envelope from a fixture.
pub(crate) fn decode_envelope(
    json: &serde_json::Value,
) -> Result<mneme_core::RecordEnvelope, String> {
    let value = decode_tagged(json)?;
    mneme_core::RecordEnvelope::from_value(&value).map_err(|diagnostics| render(&diagnostics))
}

/// Decode a fixture array of envelopes.
pub(crate) fn decode_envelopes(
    json: &[serde_json::Value],
) -> Result<Vec<mneme_core::RecordEnvelope>, String> {
    json.iter().map(decode_envelope).collect()
}

/// Render diagnostics for a failure detail.
///
/// Crate and document diagnostics are distinct types that both display their
/// code, position and message, so one renderer serves both without converting
/// either into the other.
pub(crate) fn render<T: std::fmt::Display>(diagnostics: &[T]) -> String {
    diagnostics
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

/// Resolve one case result together with its declared skip.
///
/// A declared skip never hides a failure: the decision kernel's `case_status`
/// decides, so a skipped case whose check failed is reported `failed` with the
/// concrete detail instead of reading like pending work.
pub(crate) fn finish(
    case: &crate::cases::Case,
    result: Result<(), String>,
) -> crate::summary::CaseOutcome {
    crate::summary::CaseOutcome::resolved(&case.id, case.declared_skip(), result)
}

/// Require the fixture's declared expectation to match the scenario its case id
/// selects.
///
/// A suite dispatches on the case id, so a swapped or corrupted `expect` cannot
/// silently route a case to a different scenario; it must name the scenario the
/// id selects or the case fails.
pub(crate) fn declared_expectation(
    case: &crate::cases::Case,
    scenario: &str,
) -> Result<(), String> {
    if case.expect != scenario {
        return Err(format!(
            "fixture case {} declares expectation {:?} but its id selects {scenario:?}",
            case.id, case.expect
        ));
    }
    Ok(())
}

/// Require a JSON member, render an invalid fixture.
pub(crate) fn required<'a>(
    value: Option<&'a serde_json::Value>,
    name: &str,
    case: &crate::cases::Case,
) -> Result<&'a serde_json::Value, String> {
    value.ok_or_else(|| format!("fixture case {} is missing {name}", case.id))
}

pub(crate) fn checked_path(
    root: &std::path::Path,
    file: &str,
) -> Result<std::path::PathBuf, String> {
    let relative = std::path::Path::new(file);
    if file.is_empty()
        || relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Err(format!(
            "fixture file reference {file:?} must be a relative path inside the fixture root"
        ));
    }
    Ok(root.join(relative))
}

/// Load a tagged transport document from a fixture support file.
pub(crate) fn load_document_value(
    root: &std::path::Path,
    file: &str,
) -> Result<mneme_core::Value, String> {
    let path = checked_path(root, file)?;
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    mneme_core::decode_document(&text).map_err(|diagnostic| render(&[diagnostic]))
}

/// Load raw bytes from a fixture support file.
pub(crate) fn load_fixture_bytes(root: &std::path::Path, file: &str) -> Result<Vec<u8>, String> {
    let path = checked_path(root, file)?;
    std::fs::read(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))
}

/// Load one envelope from a support file.
pub(crate) fn load_envelope(
    root: &std::path::Path,
    file: &str,
) -> Result<mneme_core::RecordEnvelope, String> {
    let value = load_document_value(root, file)?;
    mneme_core::RecordEnvelope::from_value(&value).map_err(|diagnostics| render(&diagnostics))
}

/// Load a sequence of envelopes from a support file.
pub(crate) fn load_envelopes(
    root: &std::path::Path,
    file: &str,
) -> Result<Vec<mneme_core::RecordEnvelope>, String> {
    let value = load_document_value(root, file)?;
    match value.as_sequence() {
        Some(items) => items
            .iter()
            .map(|item| {
                mneme_core::RecordEnvelope::from_value(item)
                    .map_err(|diagnostics| render(&diagnostics))
            })
            .collect(),
        None => Ok(vec![
            mneme_core::RecordEnvelope::from_value(&value)
                .map_err(|diagnostics| render(&diagnostics))?,
        ]),
    }
}

/// Resolve an inline value or a referenced support file.
pub(crate) fn resolve_value(
    root: &std::path::Path,
    inline: Option<&serde_json::Value>,
    file: Option<&String>,
    name: &str,
) -> Result<mneme_core::Value, String> {
    match (inline, file) {
        (Some(json), _) => decode_tagged(json),
        (None, Some(file)) => load_document_value(root, file),
        (None, None) => Err(format!("case is missing {name} or {name}File")),
    }
}

/// Resolve an inline envelope or a referenced support file.
pub(crate) fn resolve_envelope(
    root: &std::path::Path,
    inline: Option<&serde_json::Value>,
    file: Option<&String>,
    name: &str,
) -> Result<mneme_core::RecordEnvelope, String> {
    match (inline, file) {
        (Some(json), _) => decode_envelope(json),
        (None, Some(file)) => load_envelope(root, file),
        (None, None) => Err(format!("case is missing {name} or {name}File")),
    }
}

/// Resolve an inline envelope array or a referenced support file.
pub(crate) fn resolve_envelopes(
    root: &std::path::Path,
    inline: Option<&Vec<serde_json::Value>>,
    file: Option<&String>,
    files: Option<&Vec<String>>,
    name: &str,
) -> Result<Vec<mneme_core::RecordEnvelope>, String> {
    match (inline, file, files) {
        (Some(values), _, _) => decode_envelopes(values),
        (None, Some(file), _) => load_envelopes(root, file),
        (None, None, Some(files)) => {
            let mut envelopes = Vec::with_capacity(files.len());
            for file in files {
                envelopes.extend(load_envelopes(root, file)?);
            }
            if envelopes.is_empty() {
                return Err(format!("{name}Files must name at least one record file"));
            }
            Ok(envelopes)
        }
        (None, None, None) => Err(format!(
            "case is missing {name}, {name}File, or {name}Files"
        )),
    }
}

fn load_values(root: &std::path::Path, file: &str) -> Result<Vec<mneme_core::Value>, String> {
    let value = load_document_value(root, file)?;
    match value.as_sequence() {
        Some(items) => Ok(items.to_vec()),
        None => Ok(vec![value]),
    }
}

/// Resolve inline values or support files without decoding envelopes first.
///
/// This is the path used by schema and identity suites so envelope-level
/// diagnostics carry their batch position.
pub(crate) fn resolve_values(
    root: &std::path::Path,
    inline: Option<&Vec<serde_json::Value>>,
    file: Option<&String>,
    files: Option<&Vec<String>>,
    name: &str,
) -> Result<Vec<mneme_core::Value>, String> {
    match (inline, file, files) {
        (Some(values), _, _) => values.iter().map(decode_tagged).collect(),
        (None, Some(file), _) => load_values(root, file),
        (None, None, Some(files)) => {
            let mut values = Vec::with_capacity(files.len());
            for file in files {
                values.extend(load_values(root, file)?);
            }
            if values.is_empty() {
                return Err(format!("{name}Files must name at least one record file"));
            }
            Ok(values)
        }
        (None, None, None) => Err(format!(
            "case is missing {name}, {name}File, or {name}Files"
        )),
    }
}

pub(super) fn format_named(name: &str) -> Result<mneme_notes::Format, String> {
    match name {
        "markdown" => Ok(mneme_notes::Format::Markdown),
        "asciidoc" => Ok(mneme_notes::Format::AsciiDoc),
        other => Err(format!("unknown note format {other}")),
    }
}

pub(super) fn need<T>(
    value: Option<T>,
    name: &str,
    case: &crate::cases::Case,
) -> Result<T, String> {
    value.ok_or_else(|| format!("fixture case {} is missing {name}", case.id))
}

pub(super) fn preview_block_kind(block: &mneme_app::preview::Block) -> &'static str {
    match block {
        mneme_app::preview::Block::Heading { .. } => "Heading",
        mneme_app::preview::Block::Paragraph(_) => "Paragraph",
        mneme_app::preview::Block::List { .. } => "List",
        mneme_app::preview::Block::Code { .. } => "Code",
        mneme_app::preview::Block::Math { .. } => "Math",
        mneme_app::preview::Block::Diagram { .. } => "Diagram",
        mneme_app::preview::Block::Footnotes { .. } => "Footnotes",
        mneme_app::preview::Block::Fallback { .. } => "Fallback",
        mneme_app::preview::Block::Quote(_) => "Quote",
        mneme_app::preview::Block::Admonition { .. } => "Admonition",
        mneme_app::preview::Block::Image { .. } => "Image",
        mneme_app::preview::Block::Rule => "Rule",
        mneme_app::preview::Block::Embed { .. } => "Embed",
        mneme_app::preview::Block::View { .. } => "View",
        mneme_app::preview::Block::Query { .. } => "Query",
        mneme_app::preview::Block::Table { .. } => "Table",
    }
}

pub(super) fn vault_with_markdown<'a>(
    notes: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<
    (
        tempfile::TempDir,
        mneme_app::notes::Vault,
        std::collections::BTreeMap<String, mneme_core::RecordId>,
    ),
    String,
> {
    let (temp, _root, vault) = ui::fresh_vault()?;
    let documents = notes
        .into_iter()
        .map(|(title, source)| {
            let document = vault
                .create_note(title, mneme_notes::Format::Markdown)
                .map_err(|error| error.to_string())?;
            ui::save_note(&vault, document, source)?;
            Ok((title.to_owned(), document))
        })
        .collect::<Result<std::collections::BTreeMap<String, mneme_core::RecordId>, String>>()?;
    Ok((temp, vault, documents))
}

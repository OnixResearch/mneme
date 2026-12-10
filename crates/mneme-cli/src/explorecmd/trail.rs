//! Capability #7: Memex Trails + One-Click Crystallize (`mneme explore trail`).
//!
//! Persists cross-vault associative exploration trails atomically on disk
//! (`$XDG_STATE_HOME/mneme/trails/<name>.json` or `--trail-file <PATH>`) and
//! crystallizes any trail into a committed `mneme research` investigation record
//! with every `passageUri` hop attached as a verified revision-pinned passage
//! citation.

#![forbid(unsafe_code)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use mneme_core::{ContentDigest, ScopeClass, ScopeId, Timestamp};
use mneme_desktop::model::research::passage::Citation;
use mneme_desktop::model::research::{Attachment, MAX_ITEMS, MAX_TEXT, RecordPin, Relation};
use mneme_desktop::notes::Vault;
use serde::{Deserialize, Serialize};

/// Maximum trail JSON file size accepted on read (4 MiB).
const MAX_TRAIL_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Maximum hops allowed in one Memex trail.
const MAX_TRAIL_HOPS: usize = 1024;

/// Maximum length of a trail name.
const MAX_TRAIL_NAME_BYTES: usize = 128;

/// Maximum length of a single hop text field (label / vault / targetId / note).
const MAX_HOP_FIELD_BYTES: usize = 4096;

/// Kind of artifact visited at one hop of a Memex trail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum TrailHopKind {
    Document,
    Passage,
    Entity,
    Assertion,
    Counterfactual,
    Resonance,
}

impl TrailHopKind {
    /// Lowercase canonical name of this hop kind.
    pub const fn as_str(self) -> &'static str {
        match self {
            TrailHopKind::Document => "document",
            TrailHopKind::Passage => "passage",
            TrailHopKind::Entity => "entity",
            TrailHopKind::Assertion => "assertion",
            TrailHopKind::Counterfactual => "counterfactual",
            TrailHopKind::Resonance => "resonance",
        }
    }
}

/// One associative step in a persistent Memex trail.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrailHop {
    pub index: u64,
    pub at: String,
    pub kind: TrailHopKind,
    pub vault: String,
    pub target_id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passage_uri: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Persistent Memex trail stored as atomic JSON.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemexTrail {
    pub name: String,
    pub scope: String,
    pub created_at: String,
    pub hops: Vec<TrailHop>,
}

/// Subcommands for `mneme explore trail`.
#[derive(Clone, Debug, clap::Subcommand)]
pub enum TrailCommand {
    /// Append a hop to a named Memex trail (idempotent, atomic write).
    Add(TrailAddArgs),
    /// Inspect one Memex trail.
    Show(TrailShowArgs),
    /// List saved Memex trails.
    List(TrailListArgs),
    /// Commit a trail as a `mneme research` investigation with verified passage citations.
    Crystallize(TrailCrystallizeArgs),
}

/// Arguments for `mneme explore trail add`.
#[derive(Clone, Debug, clap::Args)]
pub struct TrailAddArgs {
    /// Trail name (used under `$XDG_STATE_HOME/mneme/trails/<name>.json`).
    pub name: String,
    /// Scope associated with this trail (`class:local`).
    #[arg(long, default_value = "user:default")]
    pub scope: String,
    /// Kind of item visited at this hop.
    #[arg(long, value_enum)]
    pub kind: TrailHopKind,
    /// Logical vault name or identifier where the target lives.
    #[arg(long, default_value = "local")]
    pub vault: String,
    /// Canonical record ID or target identifier.
    #[arg(long)]
    pub target_id: String,
    /// Human-readable label for the hop.
    #[arg(long)]
    pub label: String,
    /// Optional durable `mneme-passage:...` citation URI to attach when crystallized.
    #[arg(long)]
    pub passage_uri: Option<String>,
    /// Optional operator note explaining why this hop matters.
    #[arg(long)]
    pub note: Option<String>,
    /// Optional explicit RFC 3339 timestamp for deterministic callers/tests.
    #[arg(long)]
    pub at: Option<String>,
    /// Explicit trail JSON file path (overrides `$XDG_STATE_HOME/mneme/trails/<name>.json`).
    #[arg(long)]
    pub trail_file: Option<PathBuf>,
}

/// Arguments for `mneme explore trail show`.
#[derive(Clone, Debug, clap::Args)]
pub struct TrailShowArgs {
    /// Trail name (required unless `--trail-file` is provided).
    pub name: Option<String>,
    /// Explicit trail JSON file path.
    #[arg(long)]
    pub trail_file: Option<PathBuf>,
}

/// Arguments for `mneme explore trail list`.
#[derive(Clone, Debug, clap::Args)]
pub struct TrailListArgs {
    /// Optional directory override (defaults to `$XDG_STATE_HOME/mneme/trails`).
    #[arg(long)]
    pub trails_dir: Option<PathBuf>,
}

/// Arguments for `mneme explore trail crystallize`.
#[derive(Clone, Debug, clap::Args)]
pub struct TrailCrystallizeArgs {
    /// Target Mneme workspace root where the `mneme research` investigation is committed.
    pub root: PathBuf,
    /// Trail name (optional when `--trail-file` is supplied).
    #[arg(long)]
    pub name: Option<String>,
    /// Explicit trail JSON file path.
    #[arg(long)]
    pub trail_file: Option<PathBuf>,
    /// Target scope for the committed investigation (`class:local`).
    #[arg(long, default_value = "user:default")]
    pub scope: String,
    /// Actor recorded as committer of the investigation.
    #[arg(long, default_value = "cli")]
    pub actor: String,
    /// Investigation question (defaults to a summary naming the trail).
    #[arg(long)]
    pub question: Option<String>,
}

/// Summary of one trail entry returned by `trail_list`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrailSummary {
    pub name: String,
    pub scope: String,
    pub created_at: String,
    pub hop_count: u64,
    pub passage_count: u64,
    pub path: String,
}

/// One verified passage citation attached during `trail_crystallize`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachedPassageSummary {
    pub attachment_id: String,
    pub uri: String,
    pub document_id: String,
    pub document_revision: String,
    pub start: u64,
    pub end: u64,
    pub quote: String,
}

/// Structured result of `trail_crystallize`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrystallizeReport {
    pub research_id: String,
    pub pin: RecordPin,
    pub workspace_revision: String,
    pub scope: String,
    pub actor: String,
    pub question: String,
    pub trail_name: String,
    pub hop_count: u64,
    pub attached_passages: Vec<AttachedPassageSummary>,
}

/// Dispatch one `mneme explore trail` subcommand.
pub fn run_trail(command: &TrailCommand) -> Result<serde_json::Value, String> {
    match command {
        TrailCommand::Add(args) => trail_add(args),
        TrailCommand::Show(args) => trail_show(args),
        TrailCommand::List(args) => trail_list(args),
        TrailCommand::Crystallize(args) => trail_crystallize(args),
    }
}

/// Append a hop to a Memex trail (idempotent, atomic write via temp file + rename).
pub fn trail_add(args: &TrailAddArgs) -> Result<serde_json::Value, String> {
    validate_trail_name(&args.name)?;
    let scope = parse_scope_id(&args.scope)?.to_string();
    validate_hop_field("vault", &args.vault)?;
    validate_hop_field("targetId", &args.target_id)?;
    validate_hop_field("label", &args.label)?;
    if let Some(note) = &args.note {
        validate_optional_field("note", note)?;
    }
    let normalized_uri = match &args.passage_uri {
        Some(uri) => {
            let citation = Citation::from_uri(uri)?;
            Some(citation.uri())
        }
        None => None,
    };

    let timestamp = match &args.at {
        Some(ts) => Timestamp::parse(ts)
            .map_err(|err| format!("invalid --at timestamp `{ts}`: {err}"))?
            .to_rfc3339(),
        None => current_rfc3339()?,
    };

    let trail_path = resolve_trail_path(Some(args.name.as_str()), args.trail_file.as_deref())?;
    let mut trail = if trail_path.exists() {
        let existing = read_trail_file(&trail_path)?;
        if existing.name != args.name {
            return Err(format!(
                "trail file {} belongs to trail `{}`, not `{}`",
                trail_path.display(),
                existing.name,
                args.name
            ));
        }
        existing
    } else {
        MemexTrail {
            name: args.name.clone(),
            scope,
            created_at: timestamp.clone(),
            hops: Vec::new(),
        }
    };

    // Idempotent check: an identical hop already in the trail is returned unchanged.
    if let Some(existing_hop) = trail.hops.iter().find(|hop| {
        hop.kind == args.kind
            && hop.vault == args.vault
            && hop.target_id == args.target_id
            && hop.label == args.label
            && hop.passage_uri == normalized_uri
            && hop.note == args.note
    }) {
        return Ok(serde_json::json!({
            "added": false,
            "trailFile": trail_path.display().to_string(),
            "hop": existing_hop,
            "trail": trail,
        }));
    }

    if trail.hops.len() >= MAX_TRAIL_HOPS {
        return Err(format!(
            "trail `{}` reached the {MAX_TRAIL_HOPS}-hop bound",
            trail.name
        ));
    }

    let next_index =
        u64::try_from(trail.hops.len()).map_err(|err| format!("hop index overflow: {err}"))?;
    let hop = TrailHop {
        index: next_index,
        at: timestamp,
        kind: args.kind,
        vault: args.vault.clone(),
        target_id: args.target_id.clone(),
        label: args.label.clone(),
        passage_uri: normalized_uri,
        note: args.note.clone(),
    };
    trail.hops.push(hop.clone());
    write_trail_atomic(&trail_path, &trail)?;

    Ok(serde_json::json!({
        "added": true,
        "trailFile": trail_path.display().to_string(),
        "hop": hop,
        "trail": trail,
    }))
}

/// Inspect one saved Memex trail.
pub fn trail_show(args: &TrailShowArgs) -> Result<serde_json::Value, String> {
    let trail_path = resolve_trail_path(args.name.as_deref(), args.trail_file.as_deref())?;
    let trail = read_trail_file(&trail_path)?;
    serde_json::to_value(&trail).map_err(|err| format!("failed to serialize trail: {err}"))
}

/// List all saved Memex trails in the configured trails directory.
pub fn trail_list(args: &TrailListArgs) -> Result<serde_json::Value, String> {
    let dir = match &args.trails_dir {
        Some(custom) => custom.clone(),
        None => default_trails_dir()?,
    };
    if !dir.exists() {
        return Ok(serde_json::json!({
            "trailsDir": dir.display().to_string(),
            "trails": [],
        }));
    }

    let entries = std::fs::read_dir(&dir)
        .map_err(|err| format!("failed to read trails directory {}: {err}", dir.display()))?;
    let mut trails = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| format!("failed to read directory entry: {err}"))?;
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let trail = read_trail_file(&path)?;
        let hop_count =
            u64::try_from(trail.hops.len()).map_err(|err| format!("hop count overflow: {err}"))?;
        let passage_count = u64::try_from(
            trail
                .hops
                .iter()
                .filter(|hop| hop.passage_uri.is_some())
                .count(),
        )
        .map_err(|err| format!("passage count overflow: {err}"))?;
        trails.push(TrailSummary {
            name: trail.name,
            scope: trail.scope,
            created_at: trail.created_at,
            hop_count,
            passage_count,
            path: path.display().to_string(),
        });
    }
    trails.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.path.cmp(&b.path)));

    Ok(serde_json::json!({
        "trailsDir": dir.display().to_string(),
        "trails": trails,
    }))
}

/// Crystallize a Memex trail into a committed `mneme research` investigation record.
pub fn trail_crystallize(args: &TrailCrystallizeArgs) -> Result<serde_json::Value, String> {
    let report = crystallize_trail_report(args)?;
    serde_json::to_value(&report)
        .map_err(|err| format!("failed to serialize crystallize report: {err}"))
}

/// Typed implementation of `trail_crystallize` returning a `CrystallizeReport`.
pub fn crystallize_trail_report(args: &TrailCrystallizeArgs) -> Result<CrystallizeReport, String> {
    let trail_path = resolve_trail_path(args.name.as_deref(), args.trail_file.as_deref())?;
    let trail = read_trail_file(&trail_path)?;
    let scope = parse_scope_id(&args.scope)?;
    if args.actor.trim().is_empty() {
        return Err("actor must not be empty".to_owned());
    }

    let question = args
        .question
        .clone()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| format!("Investigation crystallized from trail `{}`", trail.name));

    let vault = Vault::open(&args.root, &args.actor, scope);
    let mut edit = vault
        .prepare_research(None, Some(&question))
        .map_err(|err| format!("failed to prepare research investigation: {err}"))?;

    edit.proposal.interpretation = build_trail_interpretation(&trail);

    let mut attached_passages = Vec::new();
    for hop in &trail.hops {
        let Some(raw_uri) = &hop.passage_uri else {
            continue;
        };
        let citation = Citation::from_uri(raw_uri)?;
        let opened = vault.open_passage(&citation).map_err(|err| {
            format!(
                "failed to verify passage citation on hop {}: {err}",
                hop.index
            )
        })?;

        let interpretation = hop_interpretation(hop);
        let relation = Relation::Organization;
        let target = "investigation".to_owned();
        let seed = serde_json::to_string(&(
            target.as_str(),
            &citation,
            interpretation.as_str(),
            relation,
        ))
        .map_err(|err| format!("failed to encode attachment identity seed: {err}"))?;
        let attachment_id = format!(
            "passage-{}",
            ContentDigest::of_source_bytes(seed.as_bytes()).to_hex()
        );

        if edit
            .proposal
            .passages
            .iter()
            .any(|existing| existing.id == attachment_id)
        {
            continue;
        }
        if edit.proposal.passages.len() >= MAX_ITEMS {
            return Err(format!(
                "trail exceeds maximum research passage attachment bound ({MAX_ITEMS})"
            ));
        }

        edit.proposal.passages.push(Attachment {
            id: attachment_id.clone(),
            target,
            citation: citation.clone(),
            interpretation,
            relation,
        });
        attached_passages.push(AttachedPassageSummary {
            attachment_id,
            uri: citation.uri(),
            document_id: citation.document,
            document_revision: citation.document_revision,
            start: citation.start,
            end: citation.end,
            quote: opened.quote,
        });
    }

    let saved = vault
        .save_research(&edit)
        .map_err(|err| format!("failed to commit crystallized research investigation: {err}"))?;

    let hop_count =
        u64::try_from(trail.hops.len()).map_err(|err| format!("hop count overflow: {err}"))?;
    Ok(CrystallizeReport {
        research_id: saved.id.clone(),
        pin: RecordPin {
            record: saved.id,
            revision: saved.record_revision,
        },
        workspace_revision: saved.workspace_revision,
        scope: args.scope.clone(),
        actor: args.actor.clone(),
        question,
        trail_name: trail.name,
        hop_count,
        attached_passages,
    })
}

fn build_trail_interpretation(trail: &MemexTrail) -> String {
    let mut summary = format!(
        "Crystallized from Memex trail `{}` (scope `{}`, created {}, {} hop(s)):\n",
        trail.name,
        trail.scope,
        trail.created_at,
        trail.hops.len()
    );
    for hop in &trail.hops {
        let mut line = format!(
            "- [{}] ({}) {}:{} — {}",
            hop.index,
            hop.kind.as_str(),
            hop.vault,
            hop.target_id,
            hop.label
        );
        if let Some(note) = &hop.note
            && !note.trim().is_empty()
        {
            line.push_str(" | ");
            line.push_str(note.trim());
        }
        line.push('\n');
        if summary.len().saturating_add(line.len()) > MAX_TEXT {
            break;
        }
        summary.push_str(&line);
    }
    clamp_research_text(&summary)
}

fn hop_interpretation(hop: &TrailHop) -> String {
    let raw = hop
        .note
        .as_deref()
        .map(str::trim)
        .filter(|note| !note.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("[hop {}] {} ({})", hop.index, hop.label, hop.vault));
    clamp_research_text(&raw)
}

fn clamp_research_text(text: &str) -> String {
    let cleaned = text.replace('\0', "");
    if cleaned.len() <= MAX_TEXT {
        return cleaned;
    }
    let mut end = MAX_TEXT;
    while end > 0 && !cleaned.is_char_boundary(end) {
        end -= 1;
    }
    cleaned[..end].to_owned()
}

fn resolve_trail_path(name: Option<&str>, trail_file: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(path) = trail_file {
        return Ok(path.to_path_buf());
    }
    let name =
        name.ok_or_else(|| "provide either a trail name or `--trail-file <PATH>`".to_owned())?;
    validate_trail_name(name)?;
    Ok(default_trails_dir()?.join(format!("{name}.json")))
}

/// Default persistent directory for Memex trails (`$XDG_STATE_HOME/mneme/trails`).
pub fn default_trails_dir() -> Result<PathBuf, String> {
    if let Some(xdg) = std::env::var_os("XDG_STATE_HOME")
        && !xdg.is_empty()
    {
        return Ok(PathBuf::from(xdg).join("mneme").join("trails"));
    }
    if let Some(home) = std::env::var_os("HOME")
        && !home.is_empty()
    {
        return Ok(PathBuf::from(home)
            .join(".local")
            .join("state")
            .join("mneme")
            .join("trails"));
    }
    Err(
        "cannot determine default trails directory: set XDG_STATE_HOME, HOME, or --trail-file"
            .to_owned(),
    )
}

fn validate_trail_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > MAX_TRAIL_NAME_BYTES {
        return Err(format!(
            "trail name must contain 1–{MAX_TRAIL_NAME_BYTES} ASCII bytes"
        ));
    }
    if name == "." || name == ".." {
        return Err("trail name must not be `.` or `..`".to_owned());
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(
            "trail name may contain only ASCII letters, digits, `-`, `_`, and `.`".to_owned(),
        );
    }
    Ok(())
}

fn validate_hop_field(field: &str, value: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.len() > MAX_HOP_FIELD_BYTES || value.contains('\0') {
        return Err(format!(
            "{field} must be non-empty, contain no NUL bytes, and be at most {MAX_HOP_FIELD_BYTES} bytes"
        ));
    }
    Ok(())
}

fn validate_optional_field(field: &str, value: &str) -> Result<(), String> {
    if value.len() > MAX_HOP_FIELD_BYTES || value.contains('\0') {
        return Err(format!(
            "{field} must contain no NUL bytes and be at most {MAX_HOP_FIELD_BYTES} bytes"
        ));
    }
    Ok(())
}

fn parse_scope_id(text: &str) -> Result<ScopeId, String> {
    let (class, local) = text
        .split_once(':')
        .ok_or_else(|| "scope must be class:local".to_owned())?;
    let class = ScopeClass::parse(class).ok_or_else(|| format!("unknown scope class `{class}`"))?;
    ScopeId::new(class, local).map_err(str::to_owned)
}

#[allow(unknown_lints, ambient_clock)] // CLI trail timestamp boundary when --at is omitted
fn current_rfc3339() -> Result<String, String> {
    let duration = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|err| format!("system clock is before the Unix epoch: {err}"))?;
    let nanos = i64::try_from(duration.as_nanos())
        .map_err(|err| format!("system clock timestamp overflow: {err}"))?;
    Ok(Timestamp::from_nanos(nanos).to_rfc3339())
}

fn read_trail_file(path: &Path) -> Result<MemexTrail, String> {
    let file = std::fs::File::open(path)
        .map_err(|err| format!("failed to open trail file {}: {err}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(MAX_TRAIL_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("failed to read trail file {}: {err}", path.display()))?;
    if bytes.len() as u64 > MAX_TRAIL_FILE_BYTES {
        return Err(format!(
            "trail file {} exceeds the 4 MiB read bound",
            path.display()
        ));
    }
    let trail: MemexTrail = serde_json::from_slice(&bytes)
        .map_err(|err| format!("failed to parse trail JSON {}: {err}", path.display()))?;
    validate_trail_name(&trail.name)?;
    Ok(trail)
}

fn write_trail_atomic(path: &Path, trail: &MemexTrail) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|err| {
        format!(
            "failed to create trails directory {}: {err}",
            parent.display()
        )
    })?;
    let bytes = serde_json::to_vec_pretty(trail)
        .map_err(|err| format!("failed to serialize trail JSON: {err}"))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|err| {
        format!(
            "failed to create temporary trail file in {}: {err}",
            parent.display()
        )
    })?;
    temp.write_all(&bytes)
        .map_err(|err| format!("failed to write temporary trail file: {err}"))?;
    temp.write_all(b"\n")
        .map_err(|err| format!("failed to write trailing newline to trail file: {err}"))?;
    temp.as_file()
        .sync_all()
        .map_err(|err| format!("failed to sync temporary trail file: {err}"))?;
    temp.persist(path).map_err(|err| {
        format!(
            "failed to atomically persist trail to {}: {}",
            path.display(),
            err.error
        )
    })?;
    Ok(())
}

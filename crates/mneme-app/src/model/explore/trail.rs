//! Capability #7: Memex Trail breadcrumb recorder, safe atomic persistence,
//! and one-click crystallization into [`crate::model::research`].
//!
//! Trails persist atomically using `O_DIRECTORY | O_NOFOLLOW` + temp staging +
//! `sync_all` + `renameat` + `fsync`, refusing symlinks and path traversal.
//! [`crystallize_to_research`] produces a real validated
//! [`crate::model::research::Edit`] plus passage attachment plan;
//! [`crystallize_trail`] commits it through [`crate::notes::Vault::save_research`].

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use super::{bounded_usize, len_u32};
use crate::model::UiError;
use crate::model::research::passage::Citation;
use crate::model::research::{Attachment, Edit, Relation, Saved};

/// Current trail persistence schema version.
pub const TRAIL_VERSION: u32 = 1;
/// Maximum hops stored in one Memex Trail.
pub const MAX_TRAIL_HOPS: u32 = 256;
/// Maximum serialized byte size of one persisted trail JSON file.
pub const MAX_TRAIL_FILE_BYTES: u64 = 512 * 1024;
/// Maximum length of a trail name in bytes.
pub const MAX_TRAIL_NAME_BYTES: u32 = 128;
/// Maximum length of one hop label or note in bytes.
pub const MAX_HOP_TEXT_BYTES: u32 = 4096;
/// Maximum trails returned by [`TrailStore::list`].
pub const MAX_LISTED_TRAILS: u32 = 256;

static TEMP_FILE_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Category of one breadcrumb hop along a Memex Trail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrailHopKind {
    Document,
    Passage,
    Entity,
    Assertion,
    Counterfactual,
    Resonance,
}

impl TrailHopKind {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Passage => "passage",
            Self::Entity => "entity",
            Self::Assertion => "assertion",
            Self::Counterfactual => "counterfactual",
            Self::Resonance => "resonance",
        }
    }
}

/// One recorded exploration step in a [`MemexTrail`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrailHop {
    pub index: u32,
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

/// Input payload when recording a new breadcrumb hop on a [`MemexTrail`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewTrailHop {
    pub at: String,
    pub kind: TrailHopKind,
    pub vault: String,
    pub target_id: String,
    pub label: String,
    pub passage_uri: Option<String>,
    pub note: Option<String>,
}

/// Persistent Memex Trail breadcrumb sequence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemexTrail {
    #[serde(default = "default_version")]
    pub version: u32,
    pub name: String,
    pub scope: String,
    pub created_at: String,
    #[serde(default)]
    pub hops: Vec<TrailHop>,
}

fn default_version() -> u32 {
    TRAIL_VERSION
}

impl MemexTrail {
    /// Start a fresh empty trail with validated name and scope.
    pub fn new(
        name: impl Into<String>,
        scope: &mneme_core::ScopeId,
        created_at: impl Into<String>,
    ) -> Result<Self, UiError> {
        let trail = Self {
            version: TRAIL_VERSION,
            name: name.into(),
            scope: scope.to_string(),
            created_at: created_at.into(),
            hops: Vec::new(),
        };
        trail.validate()?;
        Ok(trail)
    }

    /// Validate trail metadata, hop bounds, and passage URI syntax when present.
    pub fn validate(&self) -> Result<(), UiError> {
        if self.version != TRAIL_VERSION {
            return Err(UiError::State(format!(
                "unsupported trail version {}",
                self.version
            )));
        }
        validate_trail_name(&self.name)?;
        super::parse_scope(&self.scope)?;
        check_hop_text("created_at", &self.created_at)?;
        if len_u32(self.hops.len()) > MAX_TRAIL_HOPS {
            return Err(UiError::State(format!(
                "memex trail exceeds maximum of {MAX_TRAIL_HOPS} hops"
            )));
        }
        for hop in &self.hops {
            validate_hop_fields(
                &hop.at,
                &hop.vault,
                &hop.target_id,
                &hop.label,
                hop.passage_uri.as_deref(),
                hop.note.as_deref(),
            )?;
        }
        Ok(())
    }

    /// Append one breadcrumb hop, deduplicating consecutive identical hops
    /// (same kind, vault, target, passage URI, and note) so repeated clicks
    /// remain idempotent.
    pub fn record_hop(&mut self, hop: NewTrailHop) -> Result<&TrailHop, UiError> {
        validate_hop_fields(
            &hop.at,
            &hop.vault,
            &hop.target_id,
            &hop.label,
            hop.passage_uri.as_deref(),
            hop.note.as_deref(),
        )?;
        if let Some(last) = self.hops.last()
            && last.kind == hop.kind
            && last.vault == hop.vault
            && last.target_id == hop.target_id
            && last.passage_uri == hop.passage_uri
            && last.note == hop.note
        {
            return self
                .hops
                .last()
                .ok_or_else(|| UiError::State("trail hop disappeared".to_owned()));
        }
        if len_u32(self.hops.len()) >= MAX_TRAIL_HOPS {
            return Err(UiError::State(format!(
                "memex trail reached maximum of {MAX_TRAIL_HOPS} hops"
            )));
        }
        let next_index = self
            .hops
            .last()
            .map_or(1_u32, |last| last.index.saturating_add(1));
        self.hops.push(TrailHop {
            index: next_index,
            at: hop.at,
            kind: hop.kind,
            vault: hop.vault,
            target_id: hop.target_id,
            label: hop.label,
            passage_uri: hop.passage_uri,
            note: hop.note,
        });
        self.hops
            .last()
            .ok_or_else(|| UiError::State("trail hop missing after push".to_owned()))
    }

    /// Remove the hop with `index`, returning `true` when one was removed.
    pub fn remove_hop(&mut self, index: u32) -> bool {
        let before = self.hops.len();
        self.hops.retain(|hop| hop.index != index);
        self.hops.len() < before
    }

    /// Number of hops currently in the trail.
    #[must_use]
    pub fn hop_count(&self) -> u32 {
        len_u32(self.hops.len())
    }
}

/// Summary row returned by [`TrailStore::list`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrailListingEntry {
    pub name: String,
    pub scope: String,
    pub created_at: String,
    pub hop_count: u32,
    pub path: PathBuf,
}

/// Atomic, symlink-refusing trail persistence store (`<dir>/<name>.json`).
#[derive(Clone, Debug)]
pub struct TrailStore {
    directory: PathBuf,
}

impl TrailStore {
    /// Resolve the default trail directory (`$XDG_STATE_HOME/mneme/trails` or
    /// `$HOME/.local/state/mneme/trails`) without reading ambient environment.
    #[must_use]
    pub fn default_directory(
        xdg_state_home: Option<&Path>,
        home: Option<&Path>,
    ) -> Option<PathBuf> {
        if let Some(xdg) = xdg_state_home.filter(|path| !path.as_os_str().is_empty()) {
            return Some(xdg.join("mneme").join("trails"));
        }
        home.filter(|path| !path.as_os_str().is_empty()).map(|dir| {
            dir.join(".local")
                .join("state")
                .join("mneme")
                .join("trails")
        })
    }

    /// Create a store rooted at `directory`.
    #[must_use]
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    /// The directory holding `<name>.json` trail files.
    #[must_use]
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Canonical file path for a validated trail name.
    pub fn trail_path(&self, name: &str) -> Result<PathBuf, UiError> {
        validate_trail_name(name)?;
        Ok(self.directory.join(format!("{name}.json")))
    }

    /// Save `trail` atomically via private dir creation, `O_DIRECTORY | O_NOFOLLOW`
    /// dirfd, `O_CREAT | O_EXCL | O_NOFOLLOW` staging file, `sync_all`,
    /// `renameat`, and `fsync(dirfd)`.
    pub fn save(&self, trail: &MemexTrail) -> Result<PathBuf, UiError> {
        trail.validate()?;
        let encoded = serde_json::to_string_pretty(trail)?;
        let encoded_len = u64::try_from(encoded.len())
            .map_err(|_| UiError::State("trail exceeds size limit".to_owned()))?;
        if encoded_len > MAX_TRAIL_FILE_BYTES {
            return Err(UiError::State(format!(
                "trail exceeds {MAX_TRAIL_FILE_BYTES}-byte limit"
            )));
        }

        ensure_private_directory(&self.directory)?;
        let dir_fd = open_dir_nofollow(&self.directory)?;
        let file_name = format!("{}.json", trail.name);

        match rustix::fs::statat(&dir_fd, &file_name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat)
                if rustix::fs::FileType::from_raw_mode(stat.st_mode)
                    == rustix::fs::FileType::RegularFile => {}
            Ok(_) => {
                return Err(UiError::Io(
                    "refusing to overwrite non-regular or symlink trail file".to_owned(),
                ));
            }
            Err(errno) if errno == rustix::io::Errno::NOENT => {}
            Err(errno) => return Err(UiError::Io(errno.to_string())),
        }

        let serial = TEMP_FILE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let temp_name = format!(".{}.{}.{serial}.tmp", trail.name, std::process::id());
        let fd = rustix::fs::openat(
            &dir_fd,
            &temp_name,
            rustix::fs::OFlags::WRONLY
                | rustix::fs::OFlags::CREATE
                | rustix::fs::OFlags::EXCL
                | rustix::fs::OFlags::NOFOLLOW
                | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
        )
        .map_err(|errno| UiError::Io(format!("could not create staging trail file: {errno}")))?;

        let mut file = std::fs::File::from(fd);
        let write_result = file
            .write_all(encoded.as_bytes())
            .and_then(|()| file.sync_all());
        drop(file);
        if let Err(error) = write_result {
            let _ = rustix::fs::unlinkat(&dir_fd, &temp_name, rustix::fs::AtFlags::empty());
            return Err(UiError::Io(error.to_string()));
        }
        if let Err(error) = rustix::fs::renameat(&dir_fd, &temp_name, &dir_fd, &file_name) {
            let _ = rustix::fs::unlinkat(&dir_fd, &temp_name, rustix::fs::AtFlags::empty());
            return Err(UiError::Io(error.to_string()));
        }
        rustix::fs::fsync(&dir_fd)
            .map_err(|errno| UiError::Io(format!("could not fsync trail directory: {errno}")))?;
        Ok(self.directory.join(file_name))
    }

    /// Load one persisted trail by name with `O_NOFOLLOW` and strict size caps.
    pub fn load(&self, name: &str) -> Result<MemexTrail, UiError> {
        validate_trail_name(name)?;
        let dir_fd = open_dir_nofollow(&self.directory)?;
        let file_name = format!("{name}.json");
        let fd = rustix::fs::openat(
            &dir_fd,
            &file_name,
            rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        )
        .map_err(|errno| UiError::Io(format!("could not open trail {name:?}: {errno}")))?;
        let file = std::fs::File::from(fd);
        let metadata = file
            .metadata()
            .map_err(|error| UiError::Io(error.to_string()))?;
        if !metadata.file_type().is_file() {
            return Err(UiError::Io("trail path is not a regular file".to_owned()));
        }
        let mut bytes = Vec::with_capacity(4096);
        file.take(MAX_TRAIL_FILE_BYTES.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|error| UiError::Io(error.to_string()))?;
        let byte_len = u64::try_from(bytes.len())
            .map_err(|_| UiError::State("trail file exceeds size bound".to_owned()))?;
        if byte_len > MAX_TRAIL_FILE_BYTES {
            return Err(UiError::State(format!(
                "trail file exceeds {MAX_TRAIL_FILE_BYTES}-byte limit"
            )));
        }
        let trail: MemexTrail = serde_json::from_slice(&bytes)?;
        trail.validate()?;
        if trail.name != name {
            return Err(UiError::State(format!(
                "trail file {file_name} contains mismatched trail name {:?}",
                trail.name
            )));
        }
        Ok(trail)
    }

    /// List all valid saved trails in deterministic name order.
    pub fn list(&self) -> Result<Vec<TrailListingEntry>, UiError> {
        let entries = match std::fs::read_dir(&self.directory) {
            Ok(iter) => iter,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(UiError::Io(error.to_string())),
        };
        let mut names = BTreeSet::new();
        for entry in entries {
            let Ok(entry) = entry else {
                continue;
            };
            let file_name = entry.file_name();
            let Some(name_str) = file_name.to_str() else {
                continue;
            };
            if let Some(stem) = name_str.strip_suffix(".json")
                && !stem.starts_with('.')
                && validate_trail_name(stem).is_ok()
            {
                names.insert(stem.to_owned());
            }
        }
        let limit = bounded_usize(MAX_LISTED_TRAILS, MAX_LISTED_TRAILS, MAX_LISTED_TRAILS);
        let mut listed = Vec::new();
        for name in names.into_iter().take(limit) {
            if let Ok(trail) = self.load(&name)
                && let Ok(path) = self.trail_path(&name)
            {
                listed.push(TrailListingEntry {
                    name: trail.name,
                    scope: trail.scope,
                    created_at: trail.created_at,
                    hop_count: len_u32(trail.hops.len()),
                    path,
                });
            }
        }
        Ok(listed)
    }

    /// Delete a saved trail file safely via `unlinkat`, returning `true` when
    /// a file was removed.
    pub fn delete(&self, name: &str) -> Result<bool, UiError> {
        validate_trail_name(name)?;
        let dir_fd = match open_dir_nofollow(&self.directory) {
            Ok(fd) => fd,
            Err(UiError::Io(_)) if !self.directory.exists() => return Ok(false),
            Err(error) => return Err(error),
        };
        let file_name = format!("{name}.json");
        match rustix::fs::unlinkat(&dir_fd, &file_name, rustix::fs::AtFlags::empty()) {
            Ok(()) => {
                let _ = rustix::fs::fsync(&dir_fd);
                Ok(true)
            }
            Err(errno) if errno == rustix::io::Errno::NOENT => Ok(false),
            Err(errno) => Err(UiError::Io(errno.to_string())),
        }
    }
}

// ---------------------------------------------------------------------------
// Crystallize Trail -> Real crate::model::research Investigation
// ---------------------------------------------------------------------------

/// One verified passage attachment planned during trail crystallization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassageAttachmentPlan {
    pub hop_index: u32,
    pub citation: Citation,
    pub target: String,
    pub interpretation: String,
    pub relation: Relation,
}

/// One passage URI hop that could not be attached (for example, from a peer
/// vault or suppressed in the target vault), disclosed explicitly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedPassage {
    pub hop_index: u32,
    pub passage_uri: String,
    pub reason: String,
}

/// Reviewable, ready-to-commit crystallization plan turning a [`MemexTrail`]
/// into a real [`crate::model::research::Edit`] plus verified passage plan.
#[derive(Clone, Debug)]
pub struct CrystallizationPlan {
    pub trail_name: String,
    pub edit: Edit,
    pub passage_plans: Vec<PassageAttachmentPlan>,
    pub skipped_passages: Vec<SkippedPassage>,
}

/// Result of committing a crystallized trail into `mneme research`.
#[derive(Clone, Debug)]
pub struct CrystallizedResearch {
    pub trail_name: String,
    pub saved: Saved,
    pub attached_passages: u32,
    pub skipped_passages: Vec<SkippedPassage>,
}

/// Produce a real, validated [`crate::model::research::Edit`] and verified
/// passage attachment plan from `trail` against `vault`, without mutating the
/// ledger yet.
pub fn crystallize_to_research(
    vault: &crate::notes::Vault,
    trail: &MemexTrail,
    question: Option<&str>,
) -> Result<CrystallizationPlan, UiError> {
    trail.validate()?;
    let derived_question = resolve_question(trail, question);
    let mut edit = vault.prepare_research(None, Some(&derived_question))?;

    edit.proposal.interpretation = render_trail_interpretation(trail);
    edit.proposal.unresolved = collect_unresolved_questions(trail);

    let mut passage_plans = Vec::new();
    let mut skipped_passages = Vec::new();
    let mut seen_attachment_ids = BTreeSet::new();

    for hop in &trail.hops {
        let Some(uri) = hop.passage_uri.as_deref() else {
            continue;
        };
        let citation = match Citation::from_uri(uri) {
            Ok(citation) => citation,
            Err(reason) => {
                skipped_passages.push(SkippedPassage {
                    hop_index: hop.index,
                    passage_uri: uri.to_owned(),
                    reason,
                });
                continue;
            }
        };
        if let Err(error) = vault.open_passage(&citation) {
            skipped_passages.push(SkippedPassage {
                hop_index: hop.index,
                passage_uri: uri.to_owned(),
                reason: error.to_string(),
            });
            continue;
        }
        let relation = match hop.kind {
            TrailHopKind::Counterfactual => Relation::Challenge,
            TrailHopKind::Passage | TrailHopKind::Assertion => Relation::Support,
            TrailHopKind::Document | TrailHopKind::Entity | TrailHopKind::Resonance => {
                Relation::Organization
            }
        };
        let interpretation = hop_interpretation(hop);
        let target = "investigation".to_owned();
        let seed = serde_json::to_string(&(&target, &citation, &interpretation, relation))?;
        let attachment_id = format!(
            "passage-{}",
            mneme_core::ContentDigest::of_source_bytes(seed.as_bytes()).to_hex()
        );
        if !seen_attachment_ids.insert(attachment_id.clone()) {
            continue;
        }
        if edit.proposal.passages.len() >= crate::model::research::MAX_ITEMS {
            skipped_passages.push(SkippedPassage {
                hop_index: hop.index,
                passage_uri: uri.to_owned(),
                reason: "investigation item bound reached".to_owned(),
            });
            continue;
        }
        edit.proposal.passages.push(Attachment {
            id: attachment_id,
            target: target.clone(),
            citation: citation.clone(),
            interpretation: interpretation.clone(),
            relation,
        });
        passage_plans.push(PassageAttachmentPlan {
            hop_index: hop.index,
            citation,
            target,
            interpretation,
            relation,
        });
    }

    edit.proposal.validate().map_err(UiError::State)?;

    Ok(CrystallizationPlan {
        trail_name: trail.name.clone(),
        edit,
        passage_plans,
        skipped_passages,
    })
}

/// One-click crystallization: build a [`CrystallizationPlan`] and commit the
/// resulting research investigation (with every verified passage citation
/// attached) through [`crate::notes::Vault::save_research`].
pub fn crystallize_trail(
    vault: &crate::notes::Vault,
    trail: &MemexTrail,
    question: Option<&str>,
) -> Result<CrystallizedResearch, UiError> {
    let plan = crystallize_to_research(vault, trail, question)?;
    let attached_passages = len_u32(plan.passage_plans.len());
    let saved = vault.save_research(&plan.edit)?;
    Ok(CrystallizedResearch {
        trail_name: plan.trail_name,
        saved,
        attached_passages,
        skipped_passages: plan.skipped_passages,
    })
}

fn resolve_question(trail: &MemexTrail, question: Option<&str>) -> String {
    if let Some(explicit) = question.map(str::trim).filter(|text| !text.is_empty()) {
        return truncate_utf8(explicit, crate::model::research::MAX_TEXT);
    }
    let fallback = format!("Investigation crystallized from trail '{}'", trail.name);
    truncate_utf8(&fallback, crate::model::research::MAX_TEXT)
}

fn render_trail_interpretation(trail: &MemexTrail) -> String {
    let mut lines = Vec::with_capacity(trail.hops.len().saturating_add(1));
    lines.push(format!(
        "Memex trail '{}' ({} hops, created {})",
        trail.name,
        trail.hops.len(),
        trail.created_at
    ));
    for hop in &trail.hops {
        let note_suffix = hop
            .note
            .as_deref()
            .map(str::trim)
            .filter(|note| !note.is_empty())
            .map(|note| format!(" — {note}"))
            .unwrap_or_default();
        lines.push(format!(
            "{}. [{}] ({}) {}{note_suffix}",
            hop.index,
            hop.kind.label(),
            hop.vault,
            hop.label
        ));
    }
    truncate_utf8(&lines.join("\n"), crate::model::research::MAX_TEXT)
}

fn collect_unresolved_questions(trail: &MemexTrail) -> Vec<String> {
    let mut out = Vec::new();
    for hop in &trail.hops {
        if out.len() >= 16 {
            break;
        }
        if hop.kind == TrailHopKind::Counterfactual {
            let text = match hop.note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(note) => format!("Counterfactual on {}: {note}", hop.label),
                None => format!("Evaluate counterfactual impact of {}", hop.label),
            };
            out.push(truncate_utf8(&text, crate::model::research::MAX_TEXT));
        }
    }
    out
}

fn hop_interpretation(hop: &TrailHop) -> String {
    let raw = match hop.note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(note) => format!("Trail hop #{}: {} — {note}", hop.index, hop.label),
        None => format!("Trail hop #{}: {}", hop.index, hop.label),
    };
    truncate_utf8(&raw, crate::model::research::MAX_TEXT)
}

fn truncate_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    text.get(..end).unwrap_or_default().to_owned()
}

/// Validate that a trail name is safe as a single filename stem (no traversal,
/// separators, NUL, or control characters).
pub fn validate_trail_name(name: &str) -> Result<(), UiError> {
    if name.is_empty()
        || len_u32(name.len()) > MAX_TRAIL_NAME_BYTES
        || name.starts_with('.')
        || name.contains("..")
    {
        return Err(UiError::State(
            "trail name must be 1–128 bytes and cannot start with '.' or contain '..'".to_owned(),
        ));
    }
    if !name
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(UiError::State(
            "trail name may contain only ASCII letters, digits, '-', '_', and '.'".to_owned(),
        ));
    }
    Ok(())
}

fn validate_hop_fields(
    at: &str,
    vault: &str,
    target_id: &str,
    label: &str,
    passage_uri: Option<&str>,
    note: Option<&str>,
) -> Result<(), UiError> {
    check_hop_text("at", at)?;
    check_hop_text("vault", vault)?;
    check_hop_text("target_id", target_id)?;
    check_hop_text("label", label)?;
    if let Some(uri) = passage_uri {
        check_hop_text("passage_uri", uri)?;
    }
    if let Some(note_text) = note
        && (len_u32(note_text.len()) > MAX_HOP_TEXT_BYTES || note_text.contains('\0'))
    {
        return Err(UiError::State(
            "trail hop note contains NUL or exceeds byte bound".to_owned(),
        ));
    }
    Ok(())
}

fn check_hop_text(field: &str, value: &str) -> Result<(), UiError> {
    if value.trim().is_empty() || len_u32(value.len()) > MAX_HOP_TEXT_BYTES || value.contains('\0')
    {
        return Err(UiError::State(format!(
            "trail field {field:?} must be non-empty, free of NUL, and <= {MAX_HOP_TEXT_BYTES} bytes"
        )));
    }
    Ok(())
}

fn ensure_private_directory(dir: &Path) -> Result<(), UiError> {
    std::fs::create_dir_all(dir).map_err(|error| UiError::Io(error.to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn open_dir_nofollow(dir: &Path) -> Result<rustix::fd::OwnedFd, UiError> {
    rustix::fs::open(
        dir,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::DIRECTORY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map_err(|errno| UiError::Io(format!("could not open trail directory safely: {errno}")))
}

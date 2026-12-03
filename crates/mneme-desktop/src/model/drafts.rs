/// One kind of persisted draft artifact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum DraftArtifact {
    Final,
    Temporary,
    Quarantined,
}

/// One recoverable draft version found during a bounded inventory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftCandidate {
    pub draft: Draft,
    /// Editing session that owns this draft, or `None` for the document-only
    /// format written by older versions of the application.
    pub session_id: Option<String>,
    /// Monotonic version within the editing session; legacy files use zero.
    pub version: u64,
    pub artifact: DraftArtifact,
    pub(super) identity: DraftIdentity,
}

impl DraftCandidate {
    /// The exact persisted path represented by this candidate.
    pub fn path(&self) -> &std::path::Path {
        &self.identity.path
    }

    /// The corresponding final, interrupted-write, or quarantine path.
    ///
    /// This exposes the registered artifact path to recovery tooling without
    /// asking callers to reconstruct the retention participant's layout.
    pub fn artifact_path(&self, artifact: DraftArtifact) -> std::path::PathBuf {
        if self.session_id.is_some() {
            let extension = match artifact {
                DraftArtifact::Final => "json",
                DraftArtifact::Temporary => "tmp",
                DraftArtifact::Quarantined => "corrupt",
            };
            return self
                .identity
                .path
                .parent()
                .unwrap_or_else(|| std::path::Path::new(""))
                .join(format!("{:020}.{extension}", self.version));
        }
        let name = format!("{}.json", self.draft.document.to_hex());
        let legacy = self
            .identity
            .path
            .parent()
            .unwrap_or_else(|| std::path::Path::new(""))
            .join(name);
        match artifact {
            DraftArtifact::Final => legacy,
            DraftArtifact::Temporary => legacy.with_extension("json.tmp"),
            DraftArtifact::Quarantined => legacy.with_extension("json.corrupt"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DraftIdentity {
    pub(super) path: std::path::PathBuf,
    pub(super) digest: mneme_core::ContentDigest,
}

/// Complete result of discovering the drafts for one document.
#[derive(Clone, Debug)]
pub struct DraftInventory {
    pub candidates: Vec<DraftCandidate>,
    pub diagnostics: Vec<String>,
    /// False when any relevant entry was unknown, inaccessible, or exceeded
    /// the inventory bounds.
    pub complete: bool,
}

impl Default for DraftInventory {
    fn default() -> Self {
        DraftInventory {
            candidates: Vec::new(),
            diagnostics: Vec::new(),
            complete: true,
        }
    }
}

/// Where one inventoried draft artifact lives and which identity it must carry.
#[derive(Clone, Copy)]
pub(super) struct DraftLocation<'a> {
    pub(super) document: mneme_core::RecordId,
    pub(super) session_id: Option<&'a str>,
    pub(super) version: u64,
    pub(super) artifact: DraftArtifact,
    pub(super) path: &'a std::path::Path,
}

/// A recoverable unsaved source draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub document: mneme_core::RecordId,
    pub path: String,
    pub title: Option<String>,
    pub base_revision: mneme_core::WorkspaceRevisionId,
    pub source: String,
    pub idempotency_key: String,
}

pub(super) const DRAFT_SCHEMA_VERSION: u32 = 1;
pub(super) const MAX_DRAFT_FILE_BYTES: usize = 16 * 1024 * 1024;
pub(super) const MAX_DRAFT_INVENTORY_ENTRIES: usize = 10_000;
pub(super) const MAX_DRAFT_SESSION_ENTRIES: usize = 256;
pub(super) const DRAFT_OWNER_LOCK_FILE: &str = ".owner.lock";

/// The versioned wire representation used only for persisted editor drafts.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct StoredDraft {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) schema_version: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) version: Option<u64>,
    pub(super) document: String,
    pub(super) path: String,
    pub(super) title: Option<String>,
    pub(super) base_revision: String,
    pub(super) source: String,
    pub(super) idempotency_key: String,
}

pub(super) fn decode_stored_draft(
    bytes: &[u8],
    document: mneme_core::RecordId,
    session_id: Option<&str>,
    version: u64,
) -> Result<Draft, String> {
    let stored: StoredDraft = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    let stored_document =
        mneme_core::RecordId::from_hex(&stored.document).map_err(|message| message.to_owned())?;
    if stored_document != document {
        return Err("draft document identity does not match its inventory path".to_owned());
    }
    if let Some(schema_version) = stored.schema_version
        && (schema_version != DRAFT_SCHEMA_VERSION
            || stored.session_id.as_deref() != session_id
            || stored.version != Some(version))
    {
        return Err("draft session/version metadata does not match its path".to_owned());
    }
    let base_revision = mneme_core::WorkspaceRevisionId::from_hex(&stored.base_revision)
        .map_err(|message| message.to_owned())?;
    Ok(Draft {
        document,
        path: stored.path,
        title: stored.title,
        base_revision,
        source: stored.source,
        idempotency_key: stored.idempotency_key,
    })
}

pub(super) fn is_session_id(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(super) fn parse_session_artifact(value: &str) -> Option<(u64, DraftArtifact)> {
    let (version, extension) = value.split_once('.')?;
    if version.len() != 20 || !version.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let version = version.parse().ok()?;
    let artifact = match extension {
        "json" => DraftArtifact::Final,
        "tmp" => DraftArtifact::Temporary,
        "corrupt" => DraftArtifact::Quarantined,
        _ => return None,
    };
    Some((version, artifact))
}

pub(super) fn flush_directory(path: &std::path::Path) -> Result<(), super::UiError> {
    std::fs::File::open(path)
        .map_err(super::io_error)?
        .sync_all()
        .map_err(super::io_error)
}

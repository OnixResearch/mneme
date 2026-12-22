//! Vault Atlas configuration loader and read-only multi-vault inventory.
//!
//! Reads `~/.config/mneme/vaults.json` (or `--atlas <PATH>`), merges repeatable
//! `--vault <NAME=PATH>` overrides, opens every configured vault strictly
//! read-only via [`mneme_store::Workspace::open_read_only`], and produces a
//! deterministic JSON summary that gracefully marks unreachable paths as
//! `status: "unavailable"`.

use serde::{Deserialize, Serialize};

use super::{
    ExploreError, MAX_DOCUMENTS_PER_VAULT, MAX_ENTITIES_PER_VAULT, MAX_RELATIONS_PER_VAULT,
    count_u64, open_read_only, query_documents_bounded, query_entities_bounded,
    query_relations_bounded,
};

/// CLI arguments for `mneme explore atlas`.
#[derive(Clone, Debug, Default, clap::Args)]
pub struct AtlasArgs {
    /// Explicit path to a Vault Atlas JSON file (defaults to `~/.config/mneme/vaults.json`).
    #[arg(long, value_name = "PATH")]
    pub atlas: Option<std::path::PathBuf>,
    /// Override or add a named vault as `<NAME=PATH>`. Repeat as needed.
    #[arg(long = "vault", value_name = "NAME=PATH")]
    pub vaults: Vec<String>,
}

/// One configured vault entry inside the Vault Atlas.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtlasVaultConfig {
    /// Unique operator-facing name for this vault.
    pub name: String,
    /// Filesystem root directory of the Mneme workspace.
    pub path: std::path::PathBuf,
    /// Optional preferred/configured scopes for this vault.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// Optional role label (e.g. `"primary"`, `"research"`, `"bookmarks"`).
    #[serde(default)]
    pub role: Option<String>,
}

/// Loaded atlas configuration ready for read-only inspection or peer scanning.
#[derive(Clone, Debug, Default)]
pub struct LoadedAtlas {
    /// Path from which atlas config was loaded, if any file was read.
    pub atlas_path: Option<std::path::PathBuf>,
    /// Deterministic name-sorted list of configured vaults.
    pub vaults: Vec<AtlasVaultConfig>,
}

/// Read-only status summary for a single vault in the atlas.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultSummary {
    pub name: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub sequence: Option<u64>,
    pub head_revision: Option<String>,
    pub scopes: Vec<String>,
    pub record_count: u64,
    pub blob_count: u64,
    pub document_count: u64,
    pub entity_count: u64,
    pub relation_count: u64,
}

/// Top-level JSON report produced by [`run_atlas`].
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AtlasReport {
    pub atlas_path: Option<String>,
    pub vault_count: u64,
    pub available_count: u64,
    pub unavailable_count: u64,
    pub vaults: Vec<VaultSummary>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum AtlasFileDocument {
    WrappedArray {
        vaults: Vec<RawAtlasEntry>,
    },
    WrappedMap {
        vaults: std::collections::BTreeMap<String, RawMapVaultEntry>,
    },
    BareArray(Vec<RawAtlasEntry>),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAtlasEntry {
    name: String,
    path: String,
    #[serde(default)]
    scopes: Vec<String>,
    #[serde(default)]
    role: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawMapVaultEntry {
    path: String,
    #[serde(default)]
    scopes: Vec<String>,
    #[serde(default)]
    role: Option<String>,
}

/// Execute `mneme explore atlas` and return its deterministic JSON representation.
pub fn run_atlas(args: AtlasArgs) -> Result<serde_json::Value, ExploreError> {
    let report = compute_atlas(&args)?;
    serde_json::to_value(report).map_err(|error| ExploreError::Message(error.to_string()))
}

/// Compute the typed read-only Vault Atlas report.
pub fn compute_atlas(args: &AtlasArgs) -> Result<AtlasReport, ExploreError> {
    let loaded = load_atlas_config(args.atlas.as_deref(), &args.vaults)?;
    let mut summaries = Vec::with_capacity(loaded.vaults.len());
    let mut available_count: u64 = 0;
    let mut unavailable_count: u64 = 0;

    for entry in &loaded.vaults {
        let summary = inspect_vault_read_only(entry);
        if summary.status == "available" {
            available_count = available_count.saturating_add(1);
        } else {
            unavailable_count = unavailable_count.saturating_add(1);
        }
        summaries.push(summary);
    }

    Ok(AtlasReport {
        atlas_path: loaded
            .atlas_path
            .as_ref()
            .map(|path| path.display().to_string()),
        vault_count: count_u64(summaries.len()),
        available_count,
        unavailable_count,
        vaults: summaries,
    })
}

/// Resolve the default `~/.config/mneme/vaults.json` path (honoring `XDG_CONFIG_HOME`).
pub fn default_atlas_path() -> Option<std::path::PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.trim().is_empty()
    {
        return Some(
            std::path::PathBuf::from(xdg)
                .join("mneme")
                .join("vaults.json"),
        );
    }
    let home = std::env::var("HOME").ok()?;
    if home.trim().is_empty() {
        return None;
    }
    Some(
        std::path::PathBuf::from(home)
            .join(".config")
            .join("mneme")
            .join("vaults.json"),
    )
}

/// Load atlas configuration from an optional explicit path (or default path when
/// present) and merge repeatable `--vault <NAME=PATH>` overrides.
pub fn load_atlas_config(
    explicit_atlas: Option<&std::path::Path>,
    cli_overrides: &[String],
) -> Result<LoadedAtlas, ExploreError> {
    let mut by_name = std::collections::BTreeMap::<String, AtlasVaultConfig>::new();
    let atlas_path = match explicit_atlas {
        Some(path) => {
            let entries = read_atlas_file(path)?;
            for entry in entries {
                by_name.insert(entry.name.clone(), entry);
            }
            Some(path.to_path_buf())
        }
        None => match default_atlas_path() {
            Some(default_path) if default_path.is_file() => {
                let entries = read_atlas_file(&default_path)?;
                for entry in entries {
                    by_name.insert(entry.name.clone(), entry);
                }
                Some(default_path)
            }
            _ => None,
        },
    };

    for spec in cli_overrides {
        let (name, path) = parse_vault_override(spec)?;
        if let Some(existing) = by_name.get_mut(&name) {
            existing.path = path;
        } else {
            by_name.insert(
                name.clone(),
                AtlasVaultConfig {
                    name,
                    path,
                    scopes: Vec::new(),
                    role: None,
                },
            );
        }
    }

    Ok(LoadedAtlas {
        atlas_path,
        vaults: by_name.into_values().collect(),
    })
}

fn read_atlas_file(path: &std::path::Path) -> Result<Vec<AtlasVaultConfig>, ExploreError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        ExploreError::Message(format!(
            "cannot read vault atlas {}: {error}",
            path.display()
        ))
    })?;
    let document: AtlasFileDocument = serde_json::from_str(&text).map_err(|error| {
        ExploreError::Message(format!(
            "invalid vault atlas JSON {}: {error}",
            path.display()
        ))
    })?;
    let raw_entries: Vec<RawAtlasEntry> = match document {
        AtlasFileDocument::WrappedArray { vaults } | AtlasFileDocument::BareArray(vaults) => vaults,
        AtlasFileDocument::WrappedMap { vaults } => vaults
            .into_iter()
            .map(|(name, entry)| RawAtlasEntry {
                name,
                path: entry.path,
                scopes: entry.scopes,
                role: entry.role,
            })
            .collect(),
    };

    let mut entries = Vec::with_capacity(raw_entries.len());
    for raw in raw_entries {
        let name = raw.name.trim().to_owned();
        if name.is_empty() {
            return Err(ExploreError::Message(format!(
                "vault atlas {} contains an entry with an empty name",
                path.display()
            )));
        }
        let expanded = expand_tilde(raw.path.trim());
        if expanded.as_os_str().is_empty() {
            return Err(ExploreError::Message(format!(
                "vault atlas {} entry {name:?} has an empty path",
                path.display()
            )));
        }
        let mut scopes: Vec<String> = raw
            .scopes
            .into_iter()
            .map(|scope| scope.trim().to_owned())
            .filter(|scope| !scope.is_empty())
            .collect();
        scopes.sort();
        scopes.dedup();
        let role = raw
            .role
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        entries.push(AtlasVaultConfig {
            name,
            path: expanded,
            scopes,
            role,
        });
    }
    Ok(entries)
}

/// Parse one `--vault <NAME=PATH>` CLI override.
pub fn parse_vault_override(spec: &str) -> Result<(String, std::path::PathBuf), ExploreError> {
    let (raw_name, raw_path) = spec.split_once('=').ok_or_else(|| {
        ExploreError::Message(format!("invalid --vault {spec:?}: expected <NAME=PATH>"))
    })?;
    let name = raw_name.trim().to_owned();
    let path = expand_tilde(raw_path.trim());
    if name.is_empty() || path.as_os_str().is_empty() {
        return Err(ExploreError::Message(format!(
            "invalid --vault {spec:?}: both name and path must be non-empty"
        )));
    }
    Ok((name, path))
}

fn expand_tilde(raw: &str) -> std::path::PathBuf {
    if raw == "~"
        && let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return std::path::PathBuf::from(home);
    }
    if let Some(rest) = raw.strip_prefix("~/")
        && let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return std::path::PathBuf::from(home).join(rest);
    }
    std::path::PathBuf::from(raw)
}

fn inspect_vault_read_only(entry: &AtlasVaultConfig) -> VaultSummary {
    let path_display = entry.path.display().to_string();
    let workspace = match open_read_only(&entry.path) {
        Ok(workspace) => workspace,
        Err(error) => return unavailable_summary(entry, path_display, error.to_string()),
    };
    let status = match workspace.status() {
        Ok(status) => status,
        Err(error) => return unavailable_summary(entry, path_display, error.to_string()),
    };

    let docs =
        query_documents_bounded(&workspace, None, MAX_DOCUMENTS_PER_VAULT).unwrap_or_default();
    let entities =
        query_entities_bounded(&workspace, None, MAX_ENTITIES_PER_VAULT).unwrap_or_default();
    let relations =
        query_relations_bounded(&workspace, None, MAX_RELATIONS_PER_VAULT).unwrap_or_default();

    let mut scope_set = std::collections::BTreeSet::<String>::new();
    for doc in &docs {
        scope_set.insert(doc.scope.to_string());
    }
    for entity in &entities {
        scope_set.insert(entity.scope.to_string());
    }
    for relation in &relations {
        scope_set.insert(relation.scope.to_string());
    }
    if scope_set.is_empty()
        && status.record_count > 0
        && status.record_count <= 5_000
        && let Ok(snapshot) = workspace.snapshot()
    {
        for record in &snapshot.records {
            scope_set.insert(record.scope.to_string());
        }
    }
    if scope_set.is_empty() {
        for configured in &entry.scopes {
            scope_set.insert(configured.clone());
        }
    }

    VaultSummary {
        name: entry.name.clone(),
        path: path_display,
        role: entry.role.clone(),
        status: "available",
        error: None,
        sequence: Some(status.sequence),
        head_revision: Some(status.revision.to_hex()),
        scopes: scope_set.into_iter().collect(),
        record_count: count_u64(status.record_count),
        blob_count: count_u64(status.blob_count),
        document_count: count_u64(docs.len()),
        entity_count: count_u64(entities.len()),
        relation_count: count_u64(relations.len()),
    }
}

fn unavailable_summary(
    entry: &AtlasVaultConfig,
    path_display: String,
    error: String,
) -> VaultSummary {
    VaultSummary {
        name: entry.name.clone(),
        path: path_display,
        role: entry.role.clone(),
        status: "unavailable",
        error: Some(error),
        sequence: None,
        head_revision: None,
        scopes: entry.scopes.clone(),
        record_count: 0,
        blob_count: 0,
        document_count: 0,
        entity_count: 0,
        relation_count: 0,
    }
}

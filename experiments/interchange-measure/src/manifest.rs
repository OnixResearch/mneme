//! Provenance and pin verification for the frozen fixture and its live seam.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContractFile {
    pub path: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub fixture: String,
    pub fixture_sha256: String,
    pub fixture_bytes: u64,
    pub authored: bool,
    pub synthetic: bool,
    pub app_spec_revision: String,
    pub app_source_revision: String,
    pub contract: std::collections::BTreeMap<String, ContractFile>,
    pub engine_revision: String,
    pub weave_revision: String,
    pub weave_crate: String,
    pub decision_workspace_spec: String,
    pub contains_private_data: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Provenance {
    pub app_spec_revision: String,
    pub app_source_revision: String,
    pub engine_revision: String,
    pub weave_revision: String,
    pub weave_crate: String,
    pub decision_workspace_spec: String,
    pub contract_sha256: std::collections::BTreeMap<String, String>,
    pub authored: bool,
    pub synthetic: bool,
    pub contains_private_data: bool,
}

pub fn load(path: &std::path::Path) -> Result<Manifest, String> {
    let bytes = std::fs::read(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| format!("{} is not a valid manifest: {error}", path.display()))
}

pub fn verify(
    manifest: &Manifest,
    repo_root: &std::path::Path,
    crate_dir: &std::path::Path,
    fixture_bytes: &[u8],
) -> Result<(), String> {
    verify_fixture(manifest, fixture_bytes)?;
    verify_contract(manifest, repo_root)?;
    if !manifest.authored || !manifest.synthetic || manifest.contains_private_data {
        return Err("the fixture must be authored, synthetic and free of private data".to_owned());
    }
    if !is_commit_id(&manifest.app_spec_revision) || !is_commit_id(&manifest.app_source_revision) {
        return Err("app revision pins must be full 40-character commit ids".to_owned());
    }
    verify_pins(manifest, repo_root, crate_dir)?;
    Ok(())
}

fn is_commit_id(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn verify_fixture(manifest: &Manifest, bytes: &[u8]) -> Result<(), String> {
    if u64::try_from(bytes.len()).map_err(|error| error.to_string())? != manifest.fixture_bytes {
        return Err(format!(
            "fixture is {} bytes, manifest records {}",
            bytes.len(),
            manifest.fixture_bytes
        ));
    }
    let digest = crate::digest::hex(bytes);
    if digest != manifest.fixture_sha256 {
        return Err(format!(
            "fixture digest {digest} does not match the frozen {}",
            manifest.fixture_sha256
        ));
    }
    Ok(())
}

fn verify_contract(
    manifest: &Manifest,
    repo_root: &std::path::Path,
) -> Result<(), String> {
    for (name, file) in &manifest.contract {
        let path = repo_root.join(&file.path);
        let bytes = std::fs::read(&path)
            .map_err(|error| format!("cannot read contract {}: {error}", path.display()))?;
        let digest = crate::digest::hex(&bytes);
        if digest != file.sha256 {
            return Err(format!(
                "contract {name} digest {digest} does not match the frozen {}",
                file.sha256
            ));
        }
    }
    Ok(())
}

fn verify_pins(
    manifest: &Manifest,
    repo_root: &std::path::Path,
    crate_dir: &std::path::Path,
) -> Result<(), String> {
    // The experiment uses a frozen engine pin, not whatever engine the app
    // has subsequently advanced to. Read the original manifest from Git.
    let subject = format!("{}:Cargo.toml", manifest.app_source_revision);
    let pinned = std::process::Command::new("git")
        .current_dir(repo_root)
        .args(["show", &subject])
        .output()
        .map_err(|error| format!("cannot read the frozen workspace manifest: {error}"))?;
    if !pinned.status.success() {
        return Err("the frozen application commit is required in this Git checkout".to_owned());
    }
    let root = std::str::from_utf8(&pinned.stdout).map_err(|error| error.to_string())?;
    let engine = format!("rev = \"{}\"", manifest.engine_revision);
    if !root.lines().any(|line| line.starts_with("mneme-core = ") && line.contains(&engine)) {
        return Err("the workspace manifest does not pin mneme-core to the manifest revision".to_owned());
    }
    let experiment = std::fs::read_to_string(crate_dir.join("Cargo.toml"))
        .map_err(|error| format!("cannot read the experiment manifest: {error}"))?;
    if !experiment.contains(engine.as_str()) {
        return Err("the experiment does not use the application's engine revision".to_owned());
    }
    let weave = format!("rev = \"{}\"", manifest.weave_revision);
    if !experiment.contains(weave.as_str()) || !experiment.contains("universal-weave") {
        return Err("the experiment does not pin universal-weave to the manifest revision".to_owned());
    }
    Ok(())
}

pub fn provenance(manifest: &Manifest) -> Provenance {
    let mut contract_sha256 = std::collections::BTreeMap::new();
    for (name, file) in &manifest.contract {
        contract_sha256.insert(name.to_owned(), file.sha256.clone());
    }
    Provenance {
        app_spec_revision: manifest.app_spec_revision.clone(),
        app_source_revision: manifest.app_source_revision.clone(),
        engine_revision: manifest.engine_revision.clone(),
        weave_revision: manifest.weave_revision.clone(),
        weave_crate: manifest.weave_crate.clone(),
        decision_workspace_spec: manifest.decision_workspace_spec.clone(),
        contract_sha256,
        authored: manifest.authored,
        synthetic: manifest.synthetic,
        contains_private_data: manifest.contains_private_data,
    }
}

/// Names that would let a format re-enter Mneme authority rather than measure it.
pub fn forbidden_dependencies(crate_dir: &std::path::Path) -> Result<Vec<String>, String> {
    let manifest = std::fs::read_to_string(crate_dir.join("Cargo.toml"))
        .map_err(|error| format!("cannot read the experiment manifest: {error}"))?;
    let mut found = Vec::new();
    for name in [
        "mneme-store",
        "mneme-api",
        "mneme-doc",
        "mneme-memory",
        "mneme-retention",
        "mneme-recall",
    ] {
        if manifest.lines().any(|line| line.trim_start().starts_with(name)) {
            found.push(name.to_owned());
        }
    }
    Ok(found)
}

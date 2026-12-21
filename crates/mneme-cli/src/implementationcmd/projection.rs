use serde::{Deserialize, Serialize};
use sha2::Digest as _;

const MAX_PLAN_BYTES: u64 = 2 * 1024 * 1024;
const MAX_PACKAGE_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_TOTAL_SOURCE_BYTES: usize = 64 * 1024 * 1024;
const MAX_CHANGES: usize = 256;
const MAX_TASKS: usize = 8_192;
const MAX_OBLIGATIONS: usize = 16_384;
const MAX_SLICES: usize = 8_192;
const MAX_DIAGNOSTICS: usize = 64;
const MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct Plan {
    format_version: u32,
    state: String,
    changes: Vec<PlanChange>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct PlanChange {
    id: String,
    capability: String,
    kind: Option<String>,
    phase: u32,
    dependencies: Vec<String>,
    status: Option<String>,
    archive_path: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct ExperimentInventorySource {
    format_version: u32,
    state: String,
    completion_scope: String,
    changes: Vec<OptionalExperiment>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct OptionalExperiment {
    id: String,
    capability: String,
    dependencies: Vec<String>,
    status: String,
    archive_path: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct SliceMap {
    schema: String,
    version: u32,
    slices: Vec<SliceMapEntry>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct SliceMapEntry {
    task: String,
    obligations: Vec<String>,
    prerequisites: Vec<TaskReference>,
    verification_profile: String,
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct TaskReference {
    change: String,
    task: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SourceDigest {
    path: String,
    sha256: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct TaskRecord {
    id: String,
    identity_sha256: String,
    version_sha256: String,
    line: usize,
    status: String,
    text: String,
    line_sha256: String,
    source_path: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Obligation {
    id: String,
    kind: String,
    title: String,
    parent_requirement: Option<String>,
    source_path: String,
    source_sha256: String,
    identity_sha256: String,
    version_sha256: String,
}

struct ObligationSource<'a> {
    path: &'a str,
    digest: &'a str,
    heading: &'a str,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Package {
    change: PlanChangeView,
    source_status: String,
    package_path: String,
    package_source_sha256: String,
    source_files: Vec<SourceDigest>,
    task_file_sha256: String,
    tasks: Vec<TaskRecord>,
    obligations: Vec<Obligation>,
    mapping_status: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PlanChangeView {
    id: String,
    capability: String,
    kind: String,
    phase: u32,
    dependencies: Vec<String>,
    repository_status: String,
    archive_path: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Prerequisite {
    change: String,
    task: String,
    expected_work_version: String,
    trusted_receipt: Option<String>,
    status: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Slice {
    id: String,
    work_version: String,
    change: String,
    capability: String,
    task: String,
    task_sha256: String,
    mapping_sha256: String,
    package_path: String,
    source_files: Vec<SourceDigest>,
    obligation_ids: Vec<String>,
    prerequisites: Vec<Prerequisite>,
    profile_id: String,
    profile_sha256: String,
    repository_checkbox: String,
    readiness: String,
    accepted: bool,
    acceptance_authority: String,
    acceptance_receipt: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Diagnostic {
    code: String,
    path: String,
    detail: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkDocument {
    schema: String,
    version: u32,
    status: String,
    valid: bool,
    plan_path: String,
    plan_sha256: String,
    capability_inventory_path: String,
    capability_inventory_sha256: String,
    admitted_capabilities: Vec<CapabilityBinding>,
    optional_experiments: OptionalExperiments,
    plan_state: String,
    verification_profile: ProfileBinding,
    baseline_history: BaselineHistory,
    baseline_obligations: Vec<Obligation>,
    changes: Vec<Package>,
    slices: Vec<Slice>,
    diagnostics: Vec<Diagnostic>,
    handoff: Handoff,
    acceptance: AcceptanceBoundary,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BaselineHistory {
    archived_changes: Vec<ArchivedChangeHistory>,
    capability_specifications: Vec<CapabilityBaseline>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ArchivedChangeHistory {
    change: String,
    capability: String,
    source_path: String,
    source_sha256: String,
    task_file_sha256: String,
    task_identities: Vec<HistoricalTaskIdentity>,
    obligation_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoricalTaskIdentity {
    id: String,
    identity_sha256: String,
    version_sha256: String,
    source_path: String,
    /// The digest of the task's own line; the file digest is the change's
    /// `taskFileSha256`.
    line_sha256: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CapabilityBaseline {
    capability: String,
    source_path: String,
    source_sha256: String,
    archived_changes: Vec<String>,
    obligation_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CapabilityBinding {
    change: String,
    capability: String,
    kind: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct OptionalExperiments {
    format_version: u32,
    state: String,
    completion_scope: String,
    source_path: String,
    source_sha256: String,
    changes: Vec<OptionalExperiment>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProfileBinding {
    id: String,
    sha256: String,
    source_path: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Handoff {
    target_schema: String,
    status: String,
    source_kind: String,
    reason: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AcceptanceBoundary {
    authority: String,
    status: String,
    accepted_slices: usize,
    reason: String,
}

struct ReadBudget {
    used: usize,
}

struct PackageSource {
    view: Package,
    map: Option<(SliceMap, String)>,
}

struct PackageDocuments {
    source_files: Vec<SourceDigest>,
    package_hasher: sha2::Sha256,
    task_file_sha256: String,
    tasks: Vec<TaskRecord>,
    obligations: Vec<Obligation>,
}

struct SliceBuilder<'a> {
    packages_by_change: std::collections::HashMap<&'a str, &'a PackageSource>,
    task_versions: std::collections::HashMap<(&'a str, &'a str), String>,
    slices: Vec<Slice>,
    profiles: std::collections::HashMap<String, super::profile::VerificationContract>,
}

struct PackageSliceView<'a> {
    package: &'a PackageSource,
    mapping_digest: &'a str,
    tasks_by_id: std::collections::HashMap<&'a str, &'a TaskRecord>,
    obligation_ids: std::collections::HashSet<&'a str>,
}

struct PrerequisiteData {
    entries: Vec<Prerequisite>,
    has_missing_bindings: bool,
}

struct SliceIdentity<'a> {
    package: &'a PackageSource,
    entry: &'a SliceMapEntry,
    mapping_digest: &'a str,
    profile: &'a super::profile::VerificationContract,
    task: &'a TaskRecord,
}

struct SliceVersionInputs<'a> {
    package: &'a PackageSource,
    task: &'a TaskRecord,
    obligation_ids: &'a [String],
    prerequisites: &'a [Prerequisite],
    profile_id: &'a str,
    profile_digest: &'a str,
    mapping_digest: &'a str,
}

struct PlanInputs {
    plan: Plan,
    dependency_order: Vec<usize>,
    plan_digest: String,
    capability_inventory_sha256: String,
    admitted_capabilities: Vec<CapabilityBinding>,
    optional_experiments: OptionalExperiments,
    profile: super::profile::VerificationContract,
}

struct WorkDocumentParts {
    plan: Plan,
    plan_digest: String,
    capability_inventory_sha256: String,
    admitted_capabilities: Vec<CapabilityBinding>,
    optional_experiments: OptionalExperiments,
    profile: super::profile::VerificationContract,
    baseline_obligations: Vec<Obligation>,
    packages: Vec<PackageSource>,
    slices: Vec<Slice>,
    diagnostics: Vec<Diagnostic>,
}

struct PackageDirectories {
    archive_names: Vec<String>,
    active_names: std::collections::BTreeSet<String>,
}

pub(crate) fn project(root: &std::path::Path) -> (serde_json::Value, bool) {
    match project_inner(root) {
        Ok(projection) => {
            let is_valid = projection.valid;
            match serde_json::to_value(projection) {
                Ok(value) => (value, is_valid),
                Err(error) => (invalid_value("serialization", error.to_string()), false),
            }
        }
        Err(diagnostic) => (invalid_value(&diagnostic.0, diagnostic.1), false),
    }
}

fn project_inner(root: &std::path::Path) -> Result<WorkDocument, (String, String)> {
    let mut budget = ReadBudget { used: 0 };
    let inputs = load_plan_inputs(root, &mut budget)?;
    let packages = load_packages(
        root,
        &inputs.plan,
        &inputs.optional_experiments,
        &mut budget,
    )?;
    let (baseline_obligations, diagnostics) = validate_loaded_packages(
        root,
        &inputs.plan,
        &inputs.optional_experiments,
        &packages,
        &mut budget,
    )?;
    let slices = build_slices(
        root,
        &packages,
        &inputs.dependency_order,
        &inputs.profile.digest,
    )
    .map_err(|detail| ("slice-map-invalid".to_owned(), detail))?;
    if slices.len() > MAX_SLICES {
        return Err((
            "inventory-limit".to_owned(),
            "projected slice count exceeds its bound".to_owned(),
        ));
    }
    let projection = assemble_work_document(WorkDocumentParts {
        plan: inputs.plan,
        plan_digest: inputs.plan_digest,
        capability_inventory_sha256: inputs.capability_inventory_sha256,
        admitted_capabilities: inputs.admitted_capabilities,
        optional_experiments: inputs.optional_experiments,
        profile: inputs.profile,
        baseline_obligations,
        packages,
        slices,
        diagnostics,
    })?;
    validate_output_bound(&projection)?;
    Ok(projection)
}

fn load_plan_inputs(
    root: &std::path::Path,
    budget: &mut ReadBudget,
) -> Result<PlanInputs, (String, String)> {
    let (plan_text, _plan_bytes, plan_digest) =
        read_bounded(root, "docs/plan.json", MAX_PLAN_BYTES, budget)
            .map_err(|detail| ("plan-invalid".to_owned(), detail))?;
    let plan: Plan = serde_json::from_str(&plan_text).map_err(|error| {
        (
            "plan-invalid".to_owned(),
            format!("docs/plan.json: {error}"),
        )
    })?;
    let dependency_order =
        validate_plan(&plan).map_err(|detail| ("plan-invalid".to_owned(), detail))?;
    let (capability_source, _, capability_inventory_sha256) = read_bounded(
        root,
        "scripts/required-capabilities.mjs",
        MAX_PLAN_BYTES,
        budget,
    )
    .map_err(|detail| ("capability-inventory-invalid".to_owned(), detail))?;
    let required_capabilities = parse_expected_capabilities(&capability_source)
        .map_err(|detail| ("capability-inventory-invalid".to_owned(), detail))?;
    let planned_capabilities = plan
        .changes
        .iter()
        .map(|change| (change.id.clone(), change.capability.clone()))
        .collect::<std::collections::BTreeMap<_, _>>();
    if required_capabilities != planned_capabilities {
        return Err((
            "capability-inventory-mismatch".to_owned(),
            "docs/plan.json change/capability owners differ from scripts/required-capabilities.mjs"
                .to_owned(),
        ));
    }
    let admitted_capabilities = plan
        .changes
        .iter()
        .map(|change| CapabilityBinding {
            change: change.id.clone(),
            capability: change.capability.clone(),
            kind: change.kind.clone().unwrap_or_else(|| "product".to_owned()),
        })
        .collect::<Vec<_>>();
    let optional_experiments = load_optional_experiments(root, &plan, budget)
        .map_err(|detail| ("optional-inventory-invalid".to_owned(), detail))?;
    let profile = super::profile::build(root, super::profile::VerificationMode::Slice)
        .map_err(|detail| ("profile-invalid".to_owned(), detail))?;
    Ok(PlanInputs {
        plan,
        dependency_order,
        plan_digest,
        capability_inventory_sha256,
        admitted_capabilities,
        optional_experiments,
        profile,
    })
}

fn load_optional_experiments(
    root: &std::path::Path,
    plan: &Plan,
    budget: &mut ReadBudget,
) -> Result<OptionalExperiments, String> {
    let (text, _, source_sha256) =
        read_bounded(root, "docs/experiments.json", MAX_PLAN_BYTES, budget)?;
    let source: ExperimentInventorySource =
        serde_json::from_str(&text).map_err(|error| format!("docs/experiments.json: {error}"))?;
    validate_optional_experiments(&source, plan)?;
    Ok(OptionalExperiments {
        format_version: source.format_version,
        state: source.state,
        completion_scope: source.completion_scope,
        source_path: "docs/experiments.json".to_owned(),
        source_sha256,
        changes: source.changes,
    })
}

fn validate_optional_experiments(
    source: &ExperimentInventorySource,
    plan: &Plan,
) -> Result<(), String> {
    if source.format_version != 1
        || source.completion_scope != "optional"
        || !["proposal-only", "active", "complete"].contains(&source.state.as_str())
        || source.changes.len() > MAX_CHANGES
    {
        return Err(
            "docs/experiments.json has an unsupported scope, state, version, or size".to_owned(),
        );
    }
    let required_ids: std::collections::HashSet<&str> = plan
        .changes
        .iter()
        .map(|change| change.id.as_str())
        .collect();
    let required_capabilities: std::collections::HashSet<&str> = plan
        .changes
        .iter()
        .map(|change| change.capability.as_str())
        .collect();
    let optional_ids = source
        .changes
        .iter()
        .map(|change| change.id.as_str())
        .collect::<std::collections::HashSet<_>>();
    let optional_capabilities = source
        .changes
        .iter()
        .map(|change| change.capability.as_str())
        .collect::<std::collections::HashSet<_>>();
    if optional_ids.len() != source.changes.len()
        || optional_capabilities.len() != source.changes.len()
        || optional_ids.iter().any(|id| required_ids.contains(id))
        || optional_capabilities
            .iter()
            .any(|capability| required_capabilities.contains(capability))
    {
        return Err(
            "optional changes must have unique IDs and capabilities outside required scope"
                .to_owned(),
        );
    }
    for change in &source.changes {
        validate_optional_experiment(change, &source.state, &required_ids, &optional_ids)?;
    }
    refuse_optional_cycles(&source.changes)
}

/// Path names `scripts/experiments.mjs` reserves, which no change may take.
fn is_reserved_path_name(value: &str) -> bool {
    [
        ".git",
        "archive",
        "node_modules",
        ".runtime",
        ".local",
        ".mneme-loop",
        "target",
        ".direnv",
        "coverage",
        "result",
        ".lake",
        "vendor",
    ]
    .contains(&value)
        || value.starts_with("result-")
}

/// Refuse a dependency cycle among optional experiments; dependencies on
/// required changes end a chain.
fn refuse_optional_cycles(changes: &[OptionalExperiment]) -> Result<(), String> {
    let by_id: std::collections::HashMap<&str, &OptionalExperiment> = changes
        .iter()
        .map(|change| (change.id.as_str(), change))
        .collect();
    let mut finished = std::collections::HashSet::with_capacity(changes.len());
    for change in changes {
        // A path never revisits an experiment, so the inventory bounds it.
        let mut path = Vec::with_capacity(changes.len());
        let mut stack = vec![(change.id.as_str(), false)];
        while let Some((id, is_leaving)) = stack.pop() {
            if is_leaving {
                path.pop();
                finished.insert(id);
                continue;
            }
            if finished.contains(id) {
                continue;
            }
            if path.contains(&id) {
                return Err(format!(
                    "optional experiments form a dependency cycle through {id}"
                ));
            }
            let Some(node) = by_id.get(id) else {
                continue;
            };
            path.push(id);
            stack.push((id, true));
            for dependency in &node.dependencies {
                stack.push((dependency.as_str(), false));
            }
        }
    }
    Ok(())
}

fn validate_optional_experiment(
    change: &OptionalExperiment,
    inventory_state: &str,
    required_ids: &std::collections::HashSet<&str>,
    optional_ids: &std::collections::HashSet<&str>,
) -> Result<(), String> {
    if !valid_id(&change.id)
        || !valid_id(&change.capability)
        || is_reserved_path_name(&change.id)
        || is_reserved_path_name(&change.capability)
    {
        return Err(format!(
            "optional change {} has an invalid or reserved ID or capability",
            change.id
        ));
    }
    if !["planned", "in_progress", "implemented"].contains(&change.status.as_str())
        || (inventory_state == "proposal-only" && change.status != "planned")
        || (inventory_state == "complete" && change.status != "implemented")
    {
        return Err(format!(
            "optional change {} has an unsupported status",
            change.id
        ));
    }
    validate_optional_archive_path(change)?;
    validate_optional_dependencies(change, required_ids, optional_ids)
}

fn validate_optional_archive_path(change: &OptionalExperiment) -> Result<(), String> {
    match (change.status.as_str(), change.archive_path.as_deref()) {
        ("implemented", Some(path)) => {
            let name = path
                .strip_prefix("openspec/changes/archive/")
                .ok_or_else(|| {
                    format!("optional change {} has an unsafe archivePath", change.id)
                })?;
            if !valid_archive_name(name, &change.id) {
                return Err(format!(
                    "optional change {} has an invalid archivePath",
                    change.id
                ));
            }
        }
        ("implemented", None) => {
            return Err(format!(
                "implemented optional change {} has no archivePath",
                change.id
            ));
        }
        (_, Some(_)) => {
            return Err(format!(
                "unfinished optional change {} declares an archivePath",
                change.id
            ));
        }
        (_, None) => {}
    }
    Ok(())
}

fn validate_optional_dependencies(
    change: &OptionalExperiment,
    required_ids: &std::collections::HashSet<&str>,
    optional_ids: &std::collections::HashSet<&str>,
) -> Result<(), String> {
    let mut dependencies = std::collections::HashSet::with_capacity(change.dependencies.len());
    for dependency in &change.dependencies {
        if dependency == &change.id
            || !valid_id(dependency)
            || (!required_ids.contains(dependency.as_str())
                && !optional_ids.contains(dependency.as_str()))
            || !dependencies.insert(dependency.as_str())
        {
            return Err(format!(
                "optional change {} has an invalid dependency",
                change.id
            ));
        }
    }
    Ok(())
}

fn load_package_directories(
    root: &std::path::Path,
    plan: &Plan,
    optional_experiments: &OptionalExperiments,
) -> Result<PackageDirectories, (String, String)> {
    let change_ids = plan
        .changes
        .iter()
        .map(|change| change.id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    let optional_change_ids = optional_experiments
        .changes
        .iter()
        .map(|change| change.id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    let archive_names = directory_names(root, "openspec/changes/archive")
        .map_err(|detail| ("archive-invalid".to_owned(), detail))?;
    let active_names = directory_names(root, "openspec/changes")
        .map_err(|detail| ("changes-invalid".to_owned(), detail))?
        .into_iter()
        .filter(|name| name != "archive")
        .collect::<std::collections::BTreeSet<_>>();
    let mut expected_archives = plan
        .changes
        .iter()
        .filter_map(|change| {
            change
                .archive_path
                .as_ref()
                .map(|path| path.trim_start_matches("openspec/changes/archive/"))
        })
        .collect::<std::collections::BTreeSet<_>>();
    for change in &optional_experiments.changes {
        if let Some(path) = &change.archive_path {
            expected_archives.insert(path.trim_start_matches("openspec/changes/archive/"));
        }
    }
    for archive in &archive_names {
        if !expected_archives.contains(archive.as_str()) {
            return Err((
                "archive-orphan".to_owned(),
                format!(
                    "archive directory openspec/changes/archive/{archive} is not mapped by the admitted inventories"
                ),
            ));
        }
    }
    for active in &active_names {
        if !change_ids.contains(active.as_str()) && !optional_change_ids.contains(active.as_str()) {
            return Err((
                "unregistered-change".to_owned(),
                format!("active OpenSpec change {active} is absent from admitted inventories"),
            ));
        }
    }
    for change in &optional_experiments.changes {
        audit_optional_change(root, change, &archive_names, &active_names)
            .map_err(|detail| ("optional-change-invalid".to_owned(), detail))?;
    }
    Ok(PackageDirectories {
        archive_names,
        active_names,
    })
}

/// Audit one optional experiment's directories as `scripts/experiments.mjs`
/// does: an implemented one has exactly one archive and no active directory,
/// an unfinished one an active directory and no archive, and either holds
/// the change's regular artifact files.
fn audit_optional_change(
    root: &std::path::Path,
    change: &OptionalExperiment,
    archive_names: &[String],
    active_names: &std::collections::BTreeSet<String>,
) -> Result<(), String> {
    let archives = archive_names
        .iter()
        .filter(|name| valid_archive_name(name, &change.id))
        .collect::<Vec<_>>();
    let is_active = active_names.contains(&change.id);
    let base = if change.status == "implemented" {
        let ([archive], false) = (archives.as_slice(), is_active) else {
            return Err(format!(
                "implemented optional change {} needs exactly one archive and no active directory",
                change.id
            ));
        };
        format!("openspec/changes/archive/{archive}")
    } else {
        if !is_active || !archives.is_empty() {
            return Err(format!(
                "unfinished optional change {} needs an active directory and no archive",
                change.id
            ));
        }
        format!("openspec/changes/{}", change.id)
    };
    let capability_spec = format!("specs/{}/spec.md", change.capability);
    for artifact in [
        ".openspec.yaml",
        "proposal.md",
        "design.md",
        "tasks.md",
        capability_spec.as_str(),
    ] {
        let is_file = std::fs::symlink_metadata(root.join(&base).join(artifact))
            .is_ok_and(|metadata| metadata.file_type().is_file());
        if !is_file {
            return Err(format!("{base} is missing regular file {artifact}"));
        }
    }
    Ok(())
}

fn resolve_package_source(
    change: &PlanChange,
    directories: &PackageDirectories,
) -> Result<(String, String), (String, String)> {
    let status = change.status.as_deref().unwrap_or("planned");
    let active_path = format!("openspec/changes/{}", change.id);
    match status {
        "implemented" => resolve_archived_source(change, directories),
        "planned" | "in_progress" => {
            if change.archive_path.is_some() {
                return Err((
                    "archive-invalid".to_owned(),
                    format!(
                        "non-implemented change {} declares an archivePath",
                        change.id
                    ),
                ));
            }
            if !directories.active_names.contains(&change.id) {
                return Err((
                    "active-source-missing".to_owned(),
                    format!(
                        "planned change {} has no openspec/changes/{} source directory",
                        change.id, change.id
                    ),
                ));
            }
            Ok((active_path, "current-source".to_owned()))
        }
        other => Err((
            "plan-invalid".to_owned(),
            format!(
                "change {} has unsupported lifecycle status {other:?}",
                change.id
            ),
        )),
    }
}

fn resolve_archived_source(
    change: &PlanChange,
    directories: &PackageDirectories,
) -> Result<(String, String), (String, String)> {
    let archive_path = change.archive_path.as_deref().ok_or_else(|| {
        (
            "archive-invalid".to_owned(),
            format!("implemented change {} has no archivePath", change.id),
        )
    })?;
    let archive_name = archive_path
        .strip_prefix("openspec/changes/archive/")
        .ok_or_else(|| {
            (
                "archive-invalid".to_owned(),
                format!(
                    "change {} archivePath is outside openspec/changes/archive",
                    change.id
                ),
            )
        })?;
    if !valid_archive_name(archive_name, &change.id)
        || !directories
            .archive_names
            .iter()
            .any(|name| name.as_str() == archive_name)
    {
        return Err((
            "archive-invalid".to_owned(),
            format!(
                "change {} archivePath is missing, unsafe, or not bound to its id",
                change.id
            ),
        ));
    }
    if directories.active_names.contains(&change.id) {
        return Err((
            "archive-ambiguous".to_owned(),
            format!(
                "change {} exists as both active and archived OpenSpec source",
                change.id
            ),
        ));
    }
    Ok((archive_path.to_owned(), "historical-baseline".to_owned()))
}

fn load_packages(
    root: &std::path::Path,
    plan: &Plan,
    optional_experiments: &OptionalExperiments,
    budget: &mut ReadBudget,
) -> Result<Vec<PackageSource>, (String, String)> {
    let directories = load_package_directories(root, plan, optional_experiments)?;
    let mut packages = Vec::with_capacity(plan.changes.len());
    for change in &plan.changes {
        let (package_path, source_status) = resolve_package_source(change, &directories)?;
        let package = load_package(root, change, &package_path, source_status, budget)
            .map_err(|detail| ("change-source-invalid".to_owned(), detail))?;
        packages.push(package);
    }
    Ok(packages)
}

fn validate_loaded_packages(
    root: &std::path::Path,
    plan: &Plan,
    optional_experiments: &OptionalExperiments,
    packages: &[PackageSource],
    budget: &mut ReadBudget,
) -> Result<(Vec<Obligation>, Vec<Diagnostic>), (String, String)> {
    if plan.state == "complete"
        && packages
            .iter()
            .any(|package| package.view.source_status != "historical-baseline")
    {
        return Err((
            "plan-invalid".to_owned(),
            "docs/plan.json state complete includes a non-implemented change".to_owned(),
        ));
    }
    let baseline_obligations = load_baseline_specs(root, budget, plan, optional_experiments)
        .map_err(|detail| ("baseline-spec-invalid".to_owned(), detail))?;
    let task_count = packages
        .iter()
        .map(|package| package.view.tasks.len())
        .sum::<usize>();
    let obligation_count = baseline_obligations.len()
        + packages
            .iter()
            .map(|package| package.view.obligations.len())
            .sum::<usize>();
    if task_count > MAX_TASKS || obligation_count > MAX_OBLIGATIONS {
        return Err((
            "inventory-limit".to_owned(),
            "OpenSpec source inventory exceeds the bounded task or obligation limit".to_owned(),
        ));
    }
    let mut diagnostics = Vec::new();
    for package in packages {
        if package.view.source_status == "current-source" && package.map.is_none() {
            push_diagnostic(
                &mut diagnostics,
                Diagnostic {
                    code: "slice-map-missing".to_owned(),
                    path: format!("{}/implementation-slices.json", package.view.package_path),
                    detail: "active package has no explicit task-to-obligation slice map; no runnable slice is emitted".to_owned(),
                },
            );
        }
        if package.view.source_status == "historical-baseline"
            && package
                .view
                .tasks
                .iter()
                .any(|task| task.status != "checked")
        {
            return Err((
                "archive-invalid".to_owned(),
                format!(
                    "archived change {} contains an unchecked repository task",
                    package.view.change.id
                ),
            ));
        }
    }
    Ok((baseline_obligations, diagnostics))
}

fn assemble_work_document(parts: WorkDocumentParts) -> Result<WorkDocument, (String, String)> {
    let is_projection_valid = parts.diagnostics.is_empty();
    let status = if is_projection_valid {
        "projected"
    } else {
        "blocked"
    };
    let baseline_history = build_baseline_history(&parts.packages, &parts.baseline_obligations);
    let changes = parts
        .packages
        .into_iter()
        .map(|package| package.view)
        .collect::<Vec<_>>();
    Ok(WorkDocument {
        schema: "mneme.openspec-work-projection".to_owned(),
        version: 3,
        status: status.to_owned(),
        valid: is_projection_valid,
        plan_path: "docs/plan.json".to_owned(),
        plan_sha256: parts.plan_digest,
        capability_inventory_path: "scripts/required-capabilities.mjs".to_owned(),
        capability_inventory_sha256: parts.capability_inventory_sha256,
        admitted_capabilities: parts.admitted_capabilities,
        optional_experiments: parts.optional_experiments,
        plan_state: parts.plan.state,
        verification_profile: ProfileBinding {
            id: parts.profile.id,
            sha256: parts.profile.digest,
            source_path: "scripts/loop-state.mjs".to_owned(),
        },
        baseline_history,
        baseline_obligations: parts.baseline_obligations,
        changes,
        slices: parts.slices,
        diagnostics: parts.diagnostics,
        handoff: Handoff {
            target_schema: "kiln.implementation-work.v1".to_owned(),
            status: "blocked".to_owned(),
            source_kind: "OpenSpec task source is unsupported by Kiln WorkSourceKind".to_owned(),
            reason: "Kiln does not admit native OpenSpec task identities; relabeling one as another source kind would misstate source authority".to_owned(),
        },
        acceptance: AcceptanceBoundary {
            authority: "Kiln candidate-verification executor".to_owned(),
            status: "unavailable".to_owned(),
            accepted_slices: 0,
            reason: "repository plan status and task checkboxes are observations, not trusted verification receipts".to_owned(),
        },
    })
}

fn build_baseline_history(
    packages: &[PackageSource],
    baseline_obligations: &[Obligation],
) -> BaselineHistory {
    let archived_changes = packages
        .iter()
        .filter(|package| package.view.source_status == "historical-baseline")
        .map(|package| archived_change_history(&package.view))
        .collect();
    let mut specifications = std::collections::BTreeMap::<&str, Vec<&Obligation>>::new();
    for obligation in baseline_obligations {
        specifications
            .entry(obligation.source_path.as_str())
            .or_default()
            .push(obligation);
    }
    let capability_specifications = specifications
        .into_iter()
        .map(|(path, obligations)| capability_baseline(path, obligations, packages))
        .collect();
    BaselineHistory {
        archived_changes,
        capability_specifications,
    }
}

fn archived_change_history(package: &Package) -> ArchivedChangeHistory {
    let task_identities = package
        .tasks
        .iter()
        .map(|task| HistoricalTaskIdentity {
            id: task.id.clone(),
            identity_sha256: task.identity_sha256.clone(),
            version_sha256: task.version_sha256.clone(),
            source_path: task.source_path.clone(),
            line_sha256: task.line_sha256.clone(),
        })
        .collect();
    let obligation_ids = package
        .obligations
        .iter()
        .map(|obligation| obligation.id.clone())
        .collect();
    ArchivedChangeHistory {
        change: package.change.id.clone(),
        capability: package.change.capability.clone(),
        source_path: package.package_path.clone(),
        source_sha256: package.package_source_sha256.clone(),
        task_file_sha256: package.task_file_sha256.clone(),
        task_identities,
        obligation_ids,
    }
}

fn capability_baseline(
    path: &str,
    obligations: Vec<&Obligation>,
    packages: &[PackageSource],
) -> CapabilityBaseline {
    let capability = path
        .strip_prefix("openspec/specs/")
        .and_then(|name| name.strip_suffix("/spec.md"))
        .unwrap_or_default()
        .to_owned();
    let source_sha256 = obligations
        .first()
        .map_or_else(String::new, |obligation| obligation.source_sha256.clone());
    let archived_changes = packages
        .iter()
        .filter(|package| {
            package.view.source_status == "historical-baseline"
                && package.view.change.capability == capability
        })
        .map(|package| package.view.change.id.clone())
        .collect();
    let obligation_ids = obligations
        .iter()
        .map(|obligation| obligation.id.clone())
        .collect();
    CapabilityBaseline {
        capability,
        source_path: path.to_owned(),
        source_sha256,
        archived_changes,
        obligation_ids,
    }
}

fn validate_output_bound(projection: &WorkDocument) -> Result<(), (String, String)> {
    let encoded = serde_json::to_vec(projection).map_err(|error| {
        (
            "serialization".to_owned(),
            format!("projection JSON serialization failed: {error}"),
        )
    })?;
    if encoded.len() > MAX_OUTPUT_BYTES {
        return Err((
            "output-limit".to_owned(),
            format!("projection exceeds the {MAX_OUTPUT_BYTES}-byte output limit"),
        ));
    }
    Ok(())
}

fn validate_plan(plan: &Plan) -> Result<Vec<usize>, String> {
    if plan.format_version != 1
        || !["proposal-only", "active", "complete"].contains(&plan.state.as_str())
    {
        return Err(
            "docs/plan.json must use formatVersion 1 and a supported lifecycle state".to_owned(),
        );
    }
    if plan.changes.is_empty() || plan.changes.len() > MAX_CHANGES {
        return Err(format!(
            "docs/plan.json change count must be between 1 and {MAX_CHANGES}"
        ));
    }
    let mut ids = std::collections::BTreeSet::new();
    for change in &plan.changes {
        validate_plan_change(change, &mut ids)?;
    }
    for change in &plan.changes {
        for dependency in &change.dependencies {
            if !ids.contains(dependency.as_str()) {
                return Err(format!(
                    "change {} depends on missing change {dependency}",
                    change.id
                ));
            }
        }
    }
    if plan.state == "complete"
        && plan
            .changes
            .iter()
            .any(|change| change.status.as_deref() != Some("implemented"))
    {
        return Err("plan state complete requires every change to be implemented".to_owned());
    }
    dependency_first_changes(&plan.changes)
}

fn validate_plan_change<'a>(
    change: &'a PlanChange,
    ids: &mut std::collections::BTreeSet<&'a str>,
) -> Result<(), String> {
    if ids.len() >= MAX_CHANGES {
        return Err(format!("docs/plan.json change count exceeds {MAX_CHANGES}"));
    }
    if !valid_id(&change.id) || !valid_id(&change.capability) || !ids.insert(change.id.as_str()) {
        return Err(format!(
            "plan change {} has an invalid or duplicate stable id/capability",
            change.id
        ));
    }
    if let Some(kind) = &change.kind
        && !["product", "tooling"].contains(&kind.as_str())
    {
        return Err(format!(
            "change {} has unsupported kind {kind:?}",
            change.id
        ));
    }
    if change.dependencies.len() > MAX_CHANGES {
        return Err(format!("change {} exceeds its dependency bound", change.id));
    }
    let mut dependencies = std::collections::BTreeSet::new();
    for dependency in &change.dependencies {
        if dependencies.len() >= MAX_CHANGES {
            return Err(format!("change {} exceeds its dependency bound", change.id));
        }
        if dependency == &change.id || !dependencies.insert(dependency.as_str()) {
            return Err(format!(
                "change {} has a self or duplicate dependency",
                change.id
            ));
        }
    }
    if let Some(status) = &change.status
        && !["planned", "in_progress", "implemented"].contains(&status.as_str())
    {
        return Err(format!(
            "change {} has unsupported status {status:?}",
            change.id
        ));
    }
    Ok(())
}

fn parse_expected_capabilities(
    source_text: &str,
) -> Result<std::collections::BTreeMap<String, String>, String> {
    const START: &str = "export const expectedCapabilities = {";
    if source_text.matches(START).count() != 1 {
        return Err("scripts/required-capabilities.mjs must declare exactly one expectedCapabilities object".to_owned());
    }
    let start = source_text
        .find(START)
        .ok_or_else(|| "required capability map is missing".to_owned())?
        + START.len();
    let mut has_found_end = false;
    let mut capabilities = std::collections::BTreeMap::new();
    for line in source_text[start..].lines() {
        let line = line.trim();
        if line == "};" {
            has_found_end = true;
            break;
        }
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let entry = line
            .strip_suffix(',')
            .ok_or_else(|| format!("unsupported required capability entry {line:?}"))?;
        let (change, capability) = entry
            .split_once(':')
            .ok_or_else(|| format!("invalid required capability entry {line:?}"))?;
        let change = parse_js_string(change.trim())?;
        let capability = parse_js_string(capability.trim())?;
        if !valid_id(&change) || !valid_id(&capability) {
            return Err(format!(
                "required capability owner {change:?} is invalid or duplicated"
            ));
        }
        if !capabilities.contains_key(&change) && capabilities.len() >= MAX_CHANGES {
            return Err(format!(
                "required capability map exceeds {MAX_CHANGES} entries"
            ));
        }
        if capabilities.insert(change.clone(), capability).is_some() {
            return Err(format!(
                "required capability owner {change:?} is invalid or duplicated"
            ));
        }
    }
    if !has_found_end || capabilities.is_empty() {
        return Err("required capability map is empty or unterminated".to_owned());
    }
    Ok(capabilities)
}

fn parse_js_string(value: &str) -> Result<String, String> {
    let value = value
        .strip_prefix('\'')
        .and_then(|value| value.strip_suffix('\''))
        .ok_or_else(|| format!("expected a single-quoted capability value, got {value:?}"))?;
    if value.is_empty()
        || value
            .chars()
            .any(|character| character == '\'' || character == '\\')
    {
        return Err("required capability values cannot contain escapes or quotes".to_owned());
    }
    Ok(value.to_owned())
}

#[derive(PartialEq, Eq)]
enum DependencyVisit {
    Visiting,
    Resolved,
}

fn dependency_first_changes(changes: &[PlanChange]) -> Result<Vec<usize>, String> {
    let dependencies = changes
        .iter()
        .enumerate()
        .map(|(index, change)| (change.id.as_str(), (index, change.dependencies.as_slice())))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut order = Vec::with_capacity(changes.len());
    let mut state = std::collections::HashMap::with_capacity(changes.len());
    let mut next = Vec::with_capacity(changes.len());
    let mut stack = Vec::with_capacity(changes.len());
    for change in changes {
        stack.push((change.id.as_str(), None));
        while let Some((id, finishing_index)) = stack.pop() {
            if let Some(index) = finishing_index {
                state.insert(id, DependencyVisit::Resolved);
                order.push(index);
                continue;
            }
            match state.get(id) {
                Some(DependencyVisit::Resolved) => continue,
                Some(DependencyVisit::Visiting) => {
                    return Err(format!("plan dependency graph contains a cycle at {id}"));
                }
                None => {}
            }
            state.insert(id, DependencyVisit::Visiting);
            let (index, dependencies) = dependencies
                .get(id)
                .copied()
                .ok_or_else(|| format!("plan change {id} is missing from its dependency graph"))?;
            if dependencies.len() > changes.len() {
                return Err(format!("change {id} exceeds its dependency bound"));
            }
            next.clear();
            next.extend(dependencies.iter().map(String::as_str));
            next.sort_unstable();
            stack
                .try_reserve(next.len().saturating_add(1))
                .map_err(|_| "plan dependency traversal exceeds available memory".to_owned())?;
            stack.push((id, Some(index)));
            for dependency in next.iter().rev().copied() {
                if state.get(dependency) != Some(&DependencyVisit::Resolved) {
                    stack.push((dependency, None));
                }
            }
        }
    }
    Ok(order)
}

fn load_package(
    root: &std::path::Path,
    change: &PlanChange,
    package_path: &str,
    source_status: String,
    budget: &mut ReadBudget,
) -> Result<PackageSource, String> {
    let mut documents = read_package_documents(root, change, package_path, budget)?;
    let map = load_slice_map(root, package_path, budget, &mut documents)?;
    documents
        .source_files
        .sort_by(|left, right| left.path.cmp(&right.path));
    let mapping_status = if map.is_some() { "explicit" } else { "missing" }.to_owned();
    let package = Package {
        change: PlanChangeView {
            id: change.id.clone(),
            capability: change.capability.clone(),
            kind: change.kind.clone().unwrap_or_else(|| "product".to_owned()),
            phase: change.phase,
            dependencies: change.dependencies.clone(),
            repository_status: change.status.as_deref().unwrap_or("planned").to_owned(),
            archive_path: change.archive_path.clone(),
        },
        source_status,
        package_path: package_path.to_owned(),
        package_source_sha256: super::source::hex(&documents.package_hasher.finalize()),
        source_files: documents.source_files,
        task_file_sha256: documents.task_file_sha256,
        tasks: documents.tasks,
        obligations: documents.obligations,
        mapping_status,
    };
    Ok(PackageSource { view: package, map })
}

fn read_package_documents(
    root: &std::path::Path,
    change: &PlanChange,
    package_path: &str,
    budget: &mut ReadBudget,
) -> Result<PackageDocuments, String> {
    let metadata_path = format!("{package_path}/.openspec.yaml");
    let (metadata, _metadata_bytes, metadata_digest) =
        read_bounded(root, &metadata_path, 16 * 1024, budget)?;
    validate_package_metadata(&metadata).map_err(|detail| format!("{metadata_path}: {detail}"))?;

    let mut documents = PackageDocuments {
        source_files: Vec::with_capacity(133),
        package_hasher: sha2::Sha256::new(),
        task_file_sha256: String::new(),
        tasks: Vec::new(),
        obligations: Vec::new(),
    };
    documents.source_files.push(SourceDigest {
        path: metadata_path,
        sha256: metadata_digest.clone(),
    });
    documents
        .package_hasher
        .update(b"mneme-openspec-package-v1\0");
    add_package_digest(
        &mut documents.package_hasher,
        ".openspec.yaml",
        &metadata_digest,
    );

    for name in ["proposal.md", "design.md"] {
        let path = format!("{package_path}/{name}");
        let (_, _, digest) = read_bounded(root, &path, MAX_PACKAGE_FILE_BYTES, budget)?;
        add_package_digest(&mut documents.package_hasher, name, &digest);
        documents.source_files.push(SourceDigest {
            path,
            sha256: digest,
        });
    }
    let tasks_path = format!("{package_path}/tasks.md");
    let (tasks_text, _, task_file_sha256) =
        read_bounded(root, &tasks_path, MAX_PACKAGE_FILE_BYTES, budget)?;
    add_package_digest(&mut documents.package_hasher, "tasks.md", &task_file_sha256);
    documents.source_files.push(SourceDigest {
        path: tasks_path.clone(),
        sha256: task_file_sha256.clone(),
    });
    documents.tasks = parse_tasks(&tasks_text, change, &tasks_path, &task_file_sha256)?;
    documents.task_file_sha256 = task_file_sha256;
    load_package_specifications(root, change, package_path, budget, &mut documents)?;
    Ok(documents)
}

fn load_package_specifications(
    root: &std::path::Path,
    change: &PlanChange,
    package_path: &str,
    budget: &mut ReadBudget,
    documents: &mut PackageDocuments,
) -> Result<(), String> {
    let specs_path = format!("{package_path}/specs");
    let spec_names = directory_names(root, &specs_path)?;
    if spec_names.is_empty() || spec_names.len() > 128 {
        return Err(format!(
            "{specs_path} must contain between 1 and 128 specification directories"
        ));
    }
    for spec_name in spec_names {
        if !valid_id(&spec_name) {
            return Err(format!(
                "{specs_path}/{spec_name} has an invalid specification identity"
            ));
        }
        let spec_path = format!("{specs_path}/{spec_name}/spec.md");
        let (spec_text, _, spec_digest) =
            read_bounded(root, &spec_path, MAX_PACKAGE_FILE_BYTES, budget)?;
        let spec_obligations = parse_spec(
            &spec_text,
            &spec_path,
            &spec_digest,
            Some(&change.id),
            &spec_name,
        )?;
        if documents.obligations.len() + spec_obligations.len() > MAX_OBLIGATIONS {
            return Err(format!(
                "{specs_path} has no obligations or exceeds the obligation bound"
            ));
        }
        documents
            .obligations
            .try_reserve(spec_obligations.len())
            .map_err(|_| format!("{specs_path} exceeds available obligation memory"))?;
        documents.obligations.extend(spec_obligations);
        add_package_digest(&mut documents.package_hasher, &spec_path, &spec_digest);
        documents.source_files.push(SourceDigest {
            path: spec_path,
            sha256: spec_digest,
        });
    }
    if documents.obligations.is_empty() || documents.obligations.len() > MAX_OBLIGATIONS {
        return Err(format!(
            "{specs_path} has no obligations or exceeds the obligation bound"
        ));
    }
    Ok(())
}

fn load_slice_map(
    root: &std::path::Path,
    package_path: &str,
    budget: &mut ReadBudget,
    documents: &mut PackageDocuments,
) -> Result<Option<(SliceMap, String)>, String> {
    let map_path = format!("{package_path}/implementation-slices.json");
    match optional_repo_file(root, &map_path)? {
        Some(bytes) => {
            let text = String::from_utf8(bytes.clone())
                .map_err(|_| format!("{map_path} must be UTF-8"))?;
            budget.add(bytes.len(), &map_path)?;
            let digest = super::source::inventory_bytes(&bytes, &map_path)?;
            add_package_digest(
                &mut documents.package_hasher,
                "implementation-slices.json",
                &digest,
            );
            documents.source_files.push(SourceDigest {
                path: map_path.clone(),
                sha256: digest.clone(),
            });
            let parsed: SliceMap =
                serde_json::from_str(&text).map_err(|error| format!("{map_path}: {error}"))?;
            Ok(Some((parsed, digest)))
        }
        None => Ok(None),
    }
}

fn parse_tasks(
    text: &str,
    change: &PlanChange,
    path: &str,
    source_sha256: &str,
) -> Result<Vec<TaskRecord>, String> {
    let mut tasks = Vec::new();
    let mut identities = std::collections::BTreeSet::new();
    for (index, line) in text.lines().enumerate() {
        if !line.trim_start().starts_with("- [") {
            continue;
        }
        let (status, task_text) = task_checkbox(line.trim_start(), path, index + 1)?;
        let (task_id, description) = task_text.split_once(' ').ok_or_else(|| {
            format!(
                "{path}:{} task requires a numbered identity and description",
                index + 1
            )
        })?;
        if !valid_task_id(task_id) || description.trim().is_empty() || task_text.len() > 4096 {
            return Err(format!(
                "{path}:{} task identity or description is invalid",
                index + 1
            ));
        }
        if !identities.insert(task_id.to_owned()) {
            return Err(format!(
                "{path}: duplicate task identity {task_id} in {}",
                change.id
            ));
        }
        if tasks.len() >= MAX_TASKS {
            return Err(format!("{path} exceeds {MAX_TASKS} task entries"));
        }
        let id = task_id.to_owned();
        let identity_sha256 = task_identity_sha256(&change.id, &id);
        let line_sha256 = super::source::hex(&sha2::Sha256::digest(line.as_bytes()));
        tasks.push(TaskRecord {
            id,
            identity_sha256: identity_sha256.clone(),
            version_sha256: task_version_sha256(&identity_sha256, &line_sha256, source_sha256),
            line: index + 1,
            status: status.to_owned(),
            text: description.trim().to_owned(),
            line_sha256,
            source_path: path.to_owned(),
        });
    }
    if tasks.is_empty() {
        return Err(format!("{path} contains no numbered task checkboxes"));
    }
    Ok(tasks)
}

/// The status and text of one task checkbox line, which must read
/// `- [ ] <text>` or `- [x] <text>`.
fn task_checkbox<'a>(
    trimmed: &'a str,
    path: &str,
    line: usize,
) -> Result<(&'static str, &'a str), String> {
    if trimmed.len() < 7 || !trimmed.starts_with("- [") || trimmed.as_bytes().get(4) != Some(&b']')
    {
        return Err(format!("{path}:{line} has an unsupported task checkbox"));
    }
    let status = match trimmed.as_bytes().get(3) {
        Some(b' ') => "unchecked",
        Some(b'x' | b'X') => "checked",
        _ => {
            return Err(format!(
                "{path}:{line} has an unsupported task checkbox state"
            ));
        }
    };
    if trimmed.as_bytes().get(5) != Some(&b' ') {
        return Err(format!(
            "{path}:{line} task checkbox must be followed by a space"
        ));
    }
    let text = trimmed
        .get(6..)
        .ok_or_else(|| format!("{path}:{line} has an unsupported task checkbox"))?;
    Ok((status, text.trim()))
}

fn parse_spec(
    text: &str,
    path: &str,
    source_digest: &str,
    change_id: Option<&str>,
    spec_name: &str,
) -> Result<Vec<Obligation>, String> {
    let mut obligations = Vec::new();
    let mut requirement: Option<String> = None;
    let mut identities = std::collections::BTreeSet::new();
    for line in text.lines() {
        if let Some(title) = line.strip_prefix("### Requirement: ") {
            let title = title.trim();
            if title.is_empty()
                || title.len() > 512
                || !identities.insert(("requirement", title.to_owned()))
            {
                return Err(format!(
                    "{path} has an empty, oversized, or duplicate requirement heading"
                ));
            }
            let id = requirement_obligation_id(change_id, spec_name, title);
            if obligations.len() >= MAX_OBLIGATIONS {
                return Err(format!("{path} exceeds the obligation limit"));
            }
            obligations.push(make_obligation(
                id,
                "requirement",
                title,
                None,
                ObligationSource {
                    path,
                    digest: source_digest,
                    heading: line,
                },
            ));
            requirement = Some(title.to_owned());
        } else if let Some(title) = line.strip_prefix("#### Scenario: ") {
            let title = title.trim();
            if title.is_empty() || title.len() > 512 {
                return Err(format!("{path} has an empty or oversized scenario heading"));
            }
            let parent = requirement
                .as_deref()
                .ok_or_else(|| format!("{path} contains a scenario before its requirement"))?;
            if !identities.insert(("scenario", format!("{parent}\0{title}"))) {
                return Err(format!(
                    "{path} has a duplicate scenario heading under {parent}"
                ));
            }
            let id = scenario_obligation_id(change_id, spec_name, parent, title);
            if obligations.len() >= MAX_OBLIGATIONS {
                return Err(format!("{path} exceeds the obligation limit"));
            }
            obligations.push(make_obligation(
                id,
                "scenario",
                title,
                Some(parent.to_owned()),
                ObligationSource {
                    path,
                    digest: source_digest,
                    heading: line,
                },
            ));
        }
    }
    if obligations.is_empty() {
        return Err(format!(
            "{path} has no versioned Requirement/Scenario headings"
        ));
    }
    Ok(obligations)
}

fn requirement_obligation_id(change_id: Option<&str>, spec_name: &str, title: &str) -> String {
    match change_id {
        Some(change_id) => format!("change:{change_id}:spec:{spec_name}#requirement:{title}"),
        None => format!("baseline:{spec_name}#requirement:{title}"),
    }
}

fn scenario_obligation_id(
    change_id: Option<&str>,
    spec_name: &str,
    parent: &str,
    title: &str,
) -> String {
    match change_id {
        Some(change_id) => {
            format!("change:{change_id}:spec:{spec_name}#requirement:{parent}/scenario:{title}")
        }
        None => format!("baseline:{spec_name}#requirement:{parent}/scenario:{title}"),
    }
}

fn make_obligation(
    id: String,
    kind: &str,
    title: &str,
    parent_requirement: Option<String>,
    source: ObligationSource<'_>,
) -> Obligation {
    let identity = format!("{id}\0{}", source.heading);
    let identity_sha256 = super::source::hex(&sha2::Sha256::digest(identity.as_bytes()));
    let version = format!(
        "mneme-openspec-obligation-version-v1\0{identity_sha256}\0{}",
        source.digest
    );
    Obligation {
        id,
        kind: kind.to_owned(),
        title: title.to_owned(),
        parent_requirement,
        source_path: source.path.to_owned(),
        source_sha256: source.digest.to_owned(),
        identity_sha256,
        version_sha256: super::source::hex(&sha2::Sha256::digest(version.as_bytes())),
    }
}

fn task_identity_sha256(change: &str, task: &str) -> String {
    let identity = format!("mneme-openspec-task-identity-v1\0{change}\0{task}");
    super::source::hex(&sha2::Sha256::digest(identity.as_bytes()))
}

fn task_version_sha256(identity: &str, line: &str, source: &str) -> String {
    let version = format!("mneme-openspec-task-version-v1\0{identity}\0{line}\0{source}");
    super::source::hex(&sha2::Sha256::digest(version.as_bytes()))
}

fn load_baseline_specs(
    root: &std::path::Path,
    budget: &mut ReadBudget,
    plan: &Plan,
    optional_experiments: &OptionalExperiments,
) -> Result<Vec<Obligation>, String> {
    let names = directory_names(root, "openspec/specs")?;
    if names.is_empty() || names.len() > MAX_CHANGES {
        return Err(
            "openspec/specs must contain a bounded nonempty capability inventory".to_owned(),
        );
    }
    // An archived optional experiment keeps its baseline beside the required
    // ones; it stays outside required scope.
    let admitted_capabilities = plan
        .changes
        .iter()
        .map(|change| change.capability.as_str())
        .chain(
            optional_experiments
                .changes
                .iter()
                .filter(|change| change.status == "implemented")
                .map(|change| change.capability.as_str()),
        )
        .collect::<std::collections::BTreeSet<_>>();
    let archived_capabilities = plan
        .changes
        .iter()
        .filter(|change| change.status.as_deref() == Some("implemented"))
        .map(|change| change.capability.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    if names
        .iter()
        .any(|name| !admitted_capabilities.contains(name.as_str()))
        || archived_capabilities
            .iter()
            .any(|capability| !names.iter().any(|name| name == capability))
    {
        return Err("baseline spec directories do not cover archived capabilities or contain unadmitted owners".to_owned());
    }
    let mut obligations = Vec::new();
    for name in names {
        if !valid_id(&name) {
            return Err(format!(
                "openspec/specs contains invalid capability id {name:?}"
            ));
        }
        let path = format!("openspec/specs/{name}/spec.md");
        let (text, _, digest) = read_bounded(root, &path, MAX_PACKAGE_FILE_BYTES, budget)?;
        let spec_obligations = parse_spec(&text, &path, &digest, None, &name)?;
        if obligations.len() + spec_obligations.len() > MAX_OBLIGATIONS {
            return Err("baseline obligation inventory exceeds its bound".to_owned());
        }
        obligations
            .try_reserve(spec_obligations.len())
            .map_err(|_| "baseline obligation inventory exceeds available memory".to_owned())?;
        obligations.extend(spec_obligations);
    }
    if obligations.len() > MAX_OBLIGATIONS {
        return Err("baseline obligation inventory exceeds its bound".to_owned());
    }
    Ok(obligations)
}

fn build_slices(
    root: &std::path::Path,
    packages: &[PackageSource],
    dependency_order: &[usize],
    default_profile_digest: &str,
) -> Result<Vec<Slice>, String> {
    let task_count = packages
        .iter()
        .map(|package| package.view.tasks.len())
        .sum();
    let mut packages_by_change = std::collections::HashMap::with_capacity(packages.len());
    for package in packages {
        packages_by_change.insert(package.view.change.id.as_str(), package);
    }
    let mut builder = SliceBuilder {
        packages_by_change,
        task_versions: std::collections::HashMap::with_capacity(task_count),
        slices: Vec::with_capacity(task_count),
        profiles: std::collections::HashMap::with_capacity(3),
    };
    // Each slice can reference only declared change dependencies. The validated
    // plan order therefore provides final prerequisite versions before hashing.
    for &index in dependency_order {
        let package = packages
            .get(index)
            .ok_or("package missing from dependency order")?;
        if package.view.source_status == "current-source" && package.map.is_some() {
            builder.process_package(root, package)?;
        } else {
            for task in &package.view.tasks {
                builder.task_versions.insert(
                    (package.view.change.id.as_str(), task.id.as_str()),
                    historical_task_version(package, task, default_profile_digest)?,
                );
            }
        }
    }
    builder.slices.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(builder.slices)
}

impl<'a> SliceBuilder<'a> {
    fn process_package(
        &mut self,
        root: &std::path::Path,
        package: &'a PackageSource,
    ) -> Result<(), String> {
        let Some((mapping, mapping_digest)) = package.map.as_ref() else {
            return Ok(());
        };
        if mapping.schema != "mneme.openspec-slice-map" || mapping.version != 1 {
            return Err(format!(
                "{}/implementation-slices.json has an unsupported schema/version",
                package.view.package_path
            ));
        }
        if mapping.slices.len() != package.view.tasks.len() {
            return Err(format!(
                "{}/implementation-slices.json must map every task exactly once",
                package.view.package_path
            ));
        }
        let mut tasks_by_id = std::collections::HashMap::with_capacity(package.view.tasks.len());
        for task in &package.view.tasks {
            tasks_by_id.insert(task.id.as_str(), task);
        }
        let mut obligation_ids =
            std::collections::HashSet::with_capacity(package.view.obligations.len());
        for obligation in &package.view.obligations {
            obligation_ids.insert(obligation.id.as_str());
        }
        let view = PackageSliceView {
            package,
            mapping_digest,
            tasks_by_id,
            obligation_ids,
        };
        let mut mapped_tasks = std::collections::HashSet::with_capacity(mapping.slices.len());
        let mut mapped_obligations =
            std::collections::HashSet::with_capacity(package.view.obligations.len());
        for entry in &mapping.slices {
            self.process_mapping_entry(
                root,
                &view,
                entry,
                &mut mapped_tasks,
                &mut mapped_obligations,
            )?;
        }
        if mapped_tasks.len() != package.view.tasks.len() {
            return Err(format!(
                "slice map for {} omits at least one task",
                package.view.change.id
            ));
        }
        if mapped_obligations.len() != view.obligation_ids.len() {
            return Err(format!(
                "slice map for {} omits at least one requirement/scenario obligation",
                package.view.change.id
            ));
        }
        Ok(())
    }

    fn process_mapping_entry<'entry>(
        &mut self,
        root: &std::path::Path,
        view: &PackageSliceView<'a>,
        entry: &'entry SliceMapEntry,
        mapped_tasks: &mut std::collections::HashSet<&'entry str>,
        mapped_obligations: &mut std::collections::HashSet<&'entry str>,
    ) -> Result<(), String> {
        if !view.tasks_by_id.contains_key(entry.task.as_str())
            || !mapped_tasks.insert(entry.task.as_str())
        {
            return Err(format!(
                "slice map for {} has an unknown or repeated task {}",
                view.package.view.change.id, entry.task
            ));
        }
        let profile = self.load_profile(root, &entry.verification_profile)?;
        validate_entry_obligations(view, entry, mapped_obligations)?;
        let task = view
            .tasks_by_id
            .get(entry.task.as_str())
            .copied()
            .ok_or_else(|| format!("slice task {} disappeared during projection", entry.task))?;
        let prerequisites = self.prerequisites(view.package, entry)?;
        let slice = assemble_slice(
            SliceIdentity {
                package: view.package,
                entry,
                mapping_digest: view.mapping_digest,
                profile: &profile,
                task,
            },
            prerequisites,
        )?;
        self.task_versions.insert(
            (view.package.view.change.id.as_str(), task.id.as_str()),
            slice.work_version.clone(),
        );
        self.slices.push(slice);
        Ok(())
    }

    fn load_profile(
        &mut self,
        root: &std::path::Path,
        profile_name: &str,
    ) -> Result<super::profile::VerificationContract, String> {
        if let Some(profile) = self.profiles.get(profile_name) {
            return Ok(profile.clone());
        }
        let name = parse_profile_name(profile_name)?;
        let profile = super::profile::build(root, name)?;
        self.profiles
            .insert(profile_name.to_owned(), profile.clone());
        Ok(profile)
    }

    fn prerequisites(
        &self,
        package: &PackageSource,
        entry: &SliceMapEntry,
    ) -> Result<PrerequisiteData, String> {
        let mut ids = std::collections::HashSet::with_capacity(entry.prerequisites.len());
        for prerequisite in &entry.prerequisites {
            if !package
                .view
                .change
                .dependencies
                .contains(&prerequisite.change)
            {
                return Err(format!(
                    "slice {}#{} names undeclared prerequisite change {}",
                    package.view.change.id, entry.task, prerequisite.change
                ));
            }
            let target = self
                .packages_by_change
                .get(prerequisite.change.as_str())
                .ok_or_else(|| {
                    format!(
                        "slice prerequisite change {} is missing",
                        prerequisite.change
                    )
                })?;
            if !target
                .view
                .tasks
                .iter()
                .any(|task| task.id == prerequisite.task)
            {
                return Err(format!(
                    "slice {}#{} names missing prerequisite task {}#{}",
                    package.view.change.id, entry.task, prerequisite.change, prerequisite.task
                ));
            }
            if !ids.insert((prerequisite.change.as_str(), prerequisite.task.as_str())) {
                return Err(format!(
                    "slice {}#{} repeats a prerequisite",
                    package.view.change.id, entry.task
                ));
            }
        }
        let has_missing_bindings = package
            .view
            .change
            .dependencies
            .iter()
            .any(|dependency| !ids.iter().any(|(change, _)| *change == dependency));
        let mut entries = Vec::with_capacity(ids.len());
        for (change, task_id) in ids {
            let version = self.task_versions.get(&(change, task_id)).ok_or_else(|| {
                format!("prerequisite work unit {change}#{task_id} has no source version")
            })?;
            entries.push(Prerequisite {
                change: change.to_owned(),
                task: task_id.to_owned(),
                expected_work_version: version.clone(),
                trusted_receipt: None,
                status: "trusted-receipt-unavailable".to_owned(),
            });
        }
        entries.sort_unstable_by(|left, right| {
            (&left.change, &left.task).cmp(&(&right.change, &right.task))
        });
        Ok(PrerequisiteData {
            entries,
            has_missing_bindings,
        })
    }
}

fn validate_entry_obligations<'entry>(
    view: &PackageSliceView<'_>,
    entry: &'entry SliceMapEntry,
    mapped_obligations: &mut std::collections::HashSet<&'entry str>,
) -> Result<(), String> {
    let mut mapped_ids = std::collections::HashSet::with_capacity(entry.obligations.len());
    for obligation in &entry.obligations {
        if !view.obligation_ids.contains(obligation.as_str())
            || !mapped_ids.insert(obligation.as_str())
        {
            return Err(format!(
                "slice {}#{} maps an unknown or duplicate obligation {obligation}",
                view.package.view.change.id, entry.task
            ));
        }
        mapped_obligations.insert(obligation.as_str());
    }
    if mapped_ids.is_empty() {
        return Err(format!(
            "slice {}#{} must map at least one obligation",
            view.package.view.change.id, entry.task
        ));
    }
    Ok(())
}

fn assemble_slice(
    identity: SliceIdentity<'_>,
    prerequisites: PrerequisiteData,
) -> Result<Slice, String> {
    let mut obligation_ids = identity.entry.obligations.clone();
    obligation_ids.sort_unstable();
    let work_version = slice_work_version(SliceVersionInputs {
        package: identity.package,
        task: identity.task,
        obligation_ids: &obligation_ids,
        prerequisites: &prerequisites.entries,
        profile_id: &identity.profile.id,
        profile_digest: &identity.profile.digest,
        mapping_digest: identity.mapping_digest,
    })?;
    let readiness = if prerequisites.has_missing_bindings {
        "blocked-prerequisite-mapping"
    } else if !prerequisites.entries.is_empty() {
        "blocked-prerequisite-receipt-unavailable"
    } else {
        "ready-for-external-intake"
    };
    Ok(Slice {
        id: format!(
            "{}#task:{}",
            identity.package.view.change.id, identity.entry.task
        ),
        work_version,
        change: identity.package.view.change.id.clone(),
        capability: identity.package.view.change.capability.clone(),
        task: identity.task.id.clone(),
        task_sha256: identity.task.line_sha256.clone(),
        mapping_sha256: identity.mapping_digest.to_owned(),
        package_path: identity.package.view.package_path.clone(),
        source_files: identity.package.view.source_files.clone(),
        obligation_ids,
        prerequisites: prerequisites.entries,
        profile_id: identity.profile.id.clone(),
        profile_sha256: identity.profile.digest.clone(),
        repository_checkbox: identity.task.status.clone(),
        readiness: readiness.to_owned(),
        accepted: false,
        acceptance_authority: "Kiln candidate-verification executor".to_owned(),
        acceptance_receipt: None,
    })
}

fn historical_task_version(
    package: &PackageSource,
    task: &TaskRecord,
    profile_digest: &str,
) -> Result<String, String> {
    let payload = serde_json::json!({
        "schema": "mneme.openspec-task-version.v1",
        "change": package.view.change.id,
        "task": task.id,
        "taskDigest": task.line_sha256,
        "tasksFileDigest": package.view.task_file_sha256,
        "packagePath": package.view.package_path,
        "packageSourceDigest": package.view.package_source_sha256,
        "sourceFiles": package.view.source_files,
        "profileDigest": profile_digest,
    });
    let bytes = serde_json::to_vec(&payload).map_err(|error| error.to_string())?;
    Ok(super::source::hex(&sha2::Sha256::digest(bytes)))
}

fn slice_work_version(inputs: SliceVersionInputs<'_>) -> Result<String, String> {
    let prerequisites = inputs
        .prerequisites
        .iter()
        .map(|entry| (&entry.change, &entry.task, &entry.expected_work_version))
        .collect::<Vec<_>>();
    let payload = serde_json::json!({
        "schema": "mneme.openspec-work-version.v3",
        "change": inputs.package.view.change.id,
        "capability": inputs.package.view.change.capability,
        "changeKind": inputs.package.view.change.kind,
        "task": inputs.task.id,
        "taskDigest": inputs.task.line_sha256,
        "tasksFileDigest": inputs.package.view.task_file_sha256,
        "packagePath": inputs.package.view.package_path,
        "packageSourceDigest": inputs.package.view.package_source_sha256,
        "sourceFiles": inputs.package.view.source_files,
        "mappingDigest": inputs.mapping_digest,
        "obligations": inputs.obligation_ids,
        "prerequisites": prerequisites,
        "profileId": inputs.profile_id,
        "profileDigest": inputs.profile_digest,
    });
    let bytes = serde_json::to_vec(&payload).map_err(|error| error.to_string())?;
    Ok(super::source::hex(&sha2::Sha256::digest(bytes)))
}

fn validate_package_metadata(text: &str) -> Result<(), String> {
    let mut schema = None;
    let mut created = None;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(value) = line.strip_prefix("schema:") {
            if schema.replace(value.trim().to_owned()).is_some() {
                return Err("duplicate schema key".to_owned());
            }
        } else if let Some(value) = line.strip_prefix("created:") {
            if created.replace(value.trim().to_owned()).is_some() {
                return Err("duplicate created key".to_owned());
            }
        } else {
            return Err(format!("unsupported OpenSpec metadata field {line:?}"));
        }
    }
    if schema.as_deref() != Some("spec-driven") {
        return Err("schema must be spec-driven".to_owned());
    }
    let date = created.ok_or_else(|| "created date is required".to_owned())?;
    let bytes = date.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return Err("created must be a YYYY-MM-DD date".to_owned());
    }
    Ok(())
}

fn read_bounded(
    root: &std::path::Path,
    path: &str,
    maximum: u64,
    budget: &mut ReadBudget,
) -> Result<(String, Vec<u8>, String), String> {
    let (text, bytes) = super::source::read_repo_text(root, path, maximum)?;
    budget.add(bytes.len(), path)?;
    let digest = super::source::inventory_bytes(&bytes, path)?;
    Ok((text, bytes, digest))
}

fn optional_repo_file(root: &std::path::Path, relative: &str) -> Result<Option<Vec<u8>>, String> {
    let candidate = root.join(relative);
    match std::fs::symlink_metadata(&candidate) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Err(format!("{relative} must not be a symbolic link"))
        }
        Ok(metadata) if !metadata.is_file() => Err(format!("{relative} must be a regular file")),
        Ok(metadata) if metadata.len() > MAX_PACKAGE_FILE_BYTES => {
            Err(format!("{relative} exceeds its size limit"))
        }
        Ok(_) => std::fs::read(&candidate)
            .map(Some)
            .map_err(|error| format!("{relative}: {error}")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{relative}: {error}")),
    }
}

fn directory_names(root: &std::path::Path, relative: &str) -> Result<Vec<String>, String> {
    let path = super::source::safe_repo_path(root, relative)?;
    if !path.is_dir() {
        return Err(format!("{relative} must be a directory"));
    }
    let mut names = Vec::new();
    for entry in std::fs::read_dir(&path).map_err(|error| format!("{relative}: {error}"))? {
        let entry = entry.map_err(|error| format!("{relative}: {error}"))?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| format!("{relative} contains a non-UTF-8 entry"))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("{relative}/{name}: {error}"))?;
        if file_type.is_symlink() {
            return Err(format!("{relative}/{name} must not be a symbolic link"));
        }
        if file_type.is_dir() {
            if names.len() >= MAX_CHANGES {
                return Err(format!("{relative} exceeds the directory entry bound"));
            }
            names.push(name);
        } else if relative == "openspec/specs" && name == "README.md" && file_type.is_file() {
            continue;
        } else {
            return Err(format!(
                "{relative}/{name} is not an allowed directory entry"
            ));
        }
    }
    names.sort();
    Ok(names)
}

fn add_package_digest(hasher: &mut sha2::Sha256, path: &str, digest: &str) {
    hasher.update(path.as_bytes());
    hasher.update([0]);
    hasher.update(digest.as_bytes());
    hasher.update([0]);
}

fn valid_archive_name(name: &str, change_id: &str) -> bool {
    let suffix = format!("-{change_id}");
    let Some(date) = name.strip_suffix(&suffix) else {
        return false;
    };
    let bytes = date.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.bytes().enumerate().all(|(index, byte)| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || (index > 0 && byte == b'-')
        })
}

fn valid_task_id(value: &str) -> bool {
    let mut segments = value.split('.');
    let is_first_segment_numeric = segments
        .next()
        .is_some_and(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    let is_every_remaining_segment_numeric =
        segments.all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    is_first_segment_numeric
        && is_every_remaining_segment_numeric
        && value.len() <= 64
        && value.contains('.')
}

fn parse_profile_name(value: &str) -> Result<super::profile::VerificationMode, String> {
    match value {
        "bootstrap" => Ok(super::profile::VerificationMode::Bootstrap),
        "slice" => Ok(super::profile::VerificationMode::Slice),
        "full-product" => Ok(super::profile::VerificationMode::FullProduct),
        _ => Err(format!("unsupported verification profile {value:?}")),
    }
}

fn push_diagnostic(diagnostics: &mut Vec<Diagnostic>, diagnostic: Diagnostic) {
    if diagnostics.len() < MAX_DIAGNOSTICS {
        diagnostics.push(diagnostic);
    }
}

fn invalid_value(code: &str, detail: String) -> serde_json::Value {
    serde_json::json!({
        "schema": "mneme.openspec-work-projection",
        "version": 3,
        "status": "invalid",
        "valid": false,
        "planPath": "docs/plan.json",
        "planSha256": null,
        "capabilityInventoryPath": "scripts/required-capabilities.mjs",
        "capabilityInventorySha256": null,
        "admittedCapabilities": [],
        "optionalExperiments": {
            "formatVersion": 1,
            "state": "unavailable",
            "completionScope": "optional",
            "sourcePath": "docs/experiments.json",
            "sourceSha256": null,
            "changes": []
        },
        "baselineHistory": { "archivedChanges": [], "capabilitySpecifications": [] },
        "baselineObligations": [],
        "changes": [],
        "slices": [],
        "diagnostics": [{ "code": code, "path": "", "detail": detail }],
        "handoff": {
            "targetSchema": "kiln.implementation-work.v1",
            "status": "blocked",
            "sourceKind": "unsupported",
            "reason": "No source-kind mapping is available; repository text cannot create Kiln authority"
        },
        "acceptance": {
            "authority": "Kiln candidate-verification executor",
            "status": "unavailable",
            "acceptedSlices": 0
        }
    })
}

impl ReadBudget {
    fn add(&mut self, bytes: usize, path: &str) -> Result<(), String> {
        self.used = self
            .used
            .checked_add(bytes)
            .ok_or_else(|| format!("source byte accounting overflow at {path}"))?;
        if self.used > MAX_TOTAL_SOURCE_BYTES {
            return Err(format!(
                "OpenSpec input exceeds the {MAX_TOTAL_SOURCE_BYTES}-byte total source limit"
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use sha2::Digest as _;

    const REQUIREMENTS: &[(&str, &str)] = &[
        ("Example behavior", "Example use"),
        ("Audit boundary", "Honest report"),
    ];

    fn fixture() -> tempfile::TempDir {
        let temp = tempfile::tempdir().expect("temporary fixture root");
        let fixture_root = temp.path();
        let source_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for relative in [
            "Cargo.toml",
            "Cargo.lock",
            "docs/rats-integration.md",
            "flake.lock",
            "flake.nix",
            "rust-toolchain.toml",
            "scripts/check-planning.mjs",
            "scripts/loop-state.mjs",
            "scripts/test-candidate-gates.mjs",
            "scripts/verify-core-dependency.mjs",
            "scripts/verify-installed-package.mjs",
            "scripts/verify-native-ui.mjs",
        ] {
            let source = source_root.join(relative);
            let contents = std::fs::read(&source)
                .unwrap_or_else(|error| panic!("{}: {error}", source.display()));
            write(fixture_root, relative, &contents);
        }
        write(
            fixture_root,
            "openspec/specs/active-change-capability/spec.md",
            b"## Requirements\n\n### Requirement: Retained baseline\nThe baseline remains represented.\n\n#### Scenario: Baseline is visible\n- **WHEN** projection runs\n- **THEN** the baseline is retained\n",
        );
        std::fs::create_dir_all(fixture_root.join("openspec/changes/archive"))
            .expect("archive directory");
        write_package(
            fixture_root,
            "active-change",
            "in_progress",
            &[],
            false,
            &[],
        );
        write_plan(
            fixture_root,
            "active",
            &[change("active-change", "in_progress", &[], None)],
        );
        write_empty_optional_inventory(fixture_root);
        temp
    }

    fn change(
        id: &str,
        status: &str,
        dependencies: &[&str],
        archive_path: Option<String>,
    ) -> serde_json::Value {
        let mut value = serde_json::json!({
            "id": id,
            "capability": format!("{id}-capability"),
            "kind": "tooling",
            "phase": 1,
            "dependencies": dependencies,
            "status": status,
        });
        if let Some(archive_path) = archive_path {
            value["archivePath"] = serde_json::json!(archive_path);
        }
        value
    }

    fn write_plan(root: &std::path::Path, state: &str, changes: &[serde_json::Value]) {
        write(
            root,
            "docs/plan.json",
            &serde_json::to_vec(&serde_json::json!({
                "formatVersion": 1,
                "state": state,
                "changes": changes,
            }))
            .expect("plan JSON"),
        );
        let header = "export const expectedCapabilities = {\n";
        let footer = "};\n";
        let entries_bytes = changes
            .iter()
            .map(|change| {
                let id = change["id"].as_str().expect("fixture change id");
                let capability = change["capability"]
                    .as_str()
                    .expect("fixture capability id");
                10 + id.len() + capability.len()
            })
            .sum::<usize>();
        let mut capabilities = String::with_capacity(header.len() + entries_bytes + footer.len());
        capabilities.push_str(header);
        for change in changes {
            let id = change["id"].as_str().expect("fixture change id");
            let capability = change["capability"]
                .as_str()
                .expect("fixture capability id");
            capabilities.push_str(&format!("  '{id}': '{capability}',\n"));
        }
        capabilities.push_str(footer);
        write(
            root,
            "scripts/required-capabilities.mjs",
            capabilities.as_bytes(),
        );
    }

    fn write_package(
        root: &std::path::Path,
        id: &str,
        _status: &str,
        dependencies: &[(&str, &str)],
        archived: bool,
        extra_task_lines: &[&str],
    ) {
        let archive_name = format!("2026-11-13-{id}");
        let package_path = if archived {
            format!("openspec/changes/archive/{archive_name}")
        } else {
            format!("openspec/changes/{id}")
        };
        let obligations = REQUIREMENTS
            .iter()
            .flat_map(|(requirement, scenario)| {
                [
                    format!("change:{id}:spec:{id}-spec#requirement:{requirement}"),
                    format!(
                        "change:{id}:spec:{id}-spec#requirement:{requirement}/scenario:{scenario}"
                    ),
                ]
            })
            .collect::<Vec<_>>();
        let tasks = if extra_task_lines.is_empty() {
            if archived {
                "- [x] 1.1 Retain first mapped behavior.\n- [x] 1.2 Retain second mapped behavior.\n".to_owned()
            } else {
                "- [x] 1.1 Retain first mapped behavior.\n- [ ] 1.2 Retain second mapped behavior.\n".to_owned()
            }
        } else {
            extra_task_lines.join("\n") + "\n"
        };
        let slices = serde_json::json!([
            {
                "task": "1.1",
                "obligations": [obligations[0], obligations[1]],
                "prerequisites": dependencies.iter().map(|(change, task)| serde_json::json!({ "change": change, "task": task })).collect::<Vec<_>>(),
                "verificationProfile": "slice"
            },
            {
                "task": "1.2",
                "obligations": [obligations[2], obligations[3]],
                "prerequisites": dependencies.iter().map(|(change, task)| serde_json::json!({ "change": change, "task": task })).collect::<Vec<_>>(),
                "verificationProfile": "slice"
            }
        ]);
        let map = serde_json::json!({ "schema": "mneme.openspec-slice-map", "version": 1, "slices": slices });
        write(
            root,
            &format!("{package_path}/.openspec.yaml"),
            b"schema: spec-driven\ncreated: 2026-11-13\n",
        );
        write(
            root,
            &format!("{package_path}/proposal.md"),
            b"## Why\n\nA focused fixture.\n",
        );
        write(
            root,
            &format!("{package_path}/design.md"),
            b"## Design\n\nA bounded fixture.\n",
        );
        write(root, &format!("{package_path}/tasks.md"), tasks.as_bytes());
        write(
            root,
            &format!("{package_path}/specs/{id}-spec/spec.md"),
            b"## ADDED Requirements\n\n### Requirement: Example behavior\nThe example behavior is versioned.\n\n#### Scenario: Example use\n- **WHEN** work is discovered\n- **THEN** its source is bound\n\n### Requirement: Audit boundary\nLocal evidence is not acceptance.\n\n#### Scenario: Honest report\n- **WHEN** a local gate passes\n- **THEN** the receipt remains unavailable\n",
        );
        if !archived {
            write(
                root,
                &format!("{package_path}/implementation-slices.json"),
                &serde_json::to_vec(&map).expect("slice map"),
            );
        }
    }

    fn write(root: &std::path::Path, relative: &str, bytes: &[u8]) {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().expect("fixture path parent"))
            .expect("fixture directory");
        std::fs::write(path, bytes).expect("fixture file");
    }

    fn write_empty_optional_inventory(root: &std::path::Path) {
        write(
            root,
            "docs/experiments.json",
            br#"{"formatVersion":1,"state":"proposal-only","completionScope":"optional","changes":[]}"#,
        );
    }

    fn project_fixture(root: &std::path::Path) -> (serde_json::Value, bool) {
        super::project(root)
    }

    #[test]
    fn optional_experiments_stay_outside_admitted_work_and_allow_their_own_paths() {
        let temp = fixture();
        let root = temp.path();
        let optional_archive = "openspec/changes/archive/2026-11-14-optional-archived";
        write_optional_change(
            root,
            "openspec/changes/optional-active",
            "optional-active-capability",
        );
        write_optional_change(root, optional_archive, "optional-archived-capability");
        write(
            root,
            "openspec/specs/optional-archived-capability/spec.md",
            BASELINE_SPEC,
        );
        let inventory = serde_json::json!({
            "formatVersion": 1,
            "state": "active",
            "completionScope": "optional",
            "changes": [
                {
                    "id": "optional-active",
                    "capability": "optional-active-capability",
                    "dependencies": ["active-change"],
                    "status": "planned"
                },
                {
                    "id": "optional-archived",
                    "capability": "optional-archived-capability",
                    "dependencies": [],
                    "status": "implemented",
                    "archivePath": optional_archive
                }
            ]
        });
        write(
            root,
            "docs/experiments.json",
            &serde_json::to_vec(&inventory).expect("optional experiment inventory"),
        );

        let (value, valid) = project_fixture(root);

        assert!(
            valid,
            "optional experiments must not invalidate required projection"
        );
        assert_eq!(value["changes"].as_array().map(Vec::len), Some(1));
        assert_eq!(value["changes"][0]["change"]["id"], "active-change");
        assert_eq!(value["slices"].as_array().map(Vec::len), Some(2));
        assert_eq!(value["optionalExperiments"]["completionScope"], "optional");
        let inventory_bytes =
            std::fs::read(root.join("docs/experiments.json")).expect("optional inventory bytes");
        let inventory_digest =
            super::super::source::inventory_bytes(&inventory_bytes, "docs/experiments.json")
                .expect("optional inventory digest");
        assert_eq!(
            value["optionalExperiments"]["sourceSha256"],
            inventory_digest
        );
        assert_eq!(
            value["optionalExperiments"]["changes"]
                .as_array()
                .map(Vec::len),
            Some(2)
        );
        assert_eq!(
            value["optionalExperiments"]["changes"][0]["id"],
            "optional-active"
        );
        assert!(
            value["baselineHistory"]["archivedChanges"]
                .as_array()
                .expect("archived history")
                .iter()
                .all(|change| change["change"] != "optional-archived")
        );
    }

    const BASELINE_SPEC: &[u8] = b"## Requirements\n\n### Requirement: Retained baseline\nThe baseline remains represented.\n\n#### Scenario: Baseline is visible\n- **WHEN** projection runs\n- **THEN** the baseline is retained\n";

    /// Write the regular artifact files of an optional change at `base`.
    fn write_optional_change(root: &std::path::Path, base: &str, capability: &str) {
        for artifact in [".openspec.yaml", "proposal.md", "design.md", "tasks.md"] {
            write(root, &format!("{base}/{artifact}"), b"synthetic\n");
        }
        write(
            root,
            &format!("{base}/specs/{capability}/spec.md"),
            BASELINE_SPEC,
        );
    }

    /// Project with a one-change optional inventory and return the first
    /// diagnostic code, or `None` when the projection is valid.
    fn optional_refusal(
        root: &std::path::Path,
        changes: serde_json::Value,
    ) -> Option<serde_json::Value> {
        let inventory = serde_json::json!({
            "formatVersion": 1,
            "state": "active",
            "completionScope": "optional",
            "changes": changes
        });
        write(
            root,
            "docs/experiments.json",
            &serde_json::to_vec(&inventory).expect("optional experiment inventory"),
        );
        let (value, valid) = project_fixture(root);
        (!valid).then(|| value["diagnostics"][0]["code"].clone())
    }

    #[test]
    fn an_optional_directory_without_its_artifacts_is_refused() {
        let temp = fixture();
        std::fs::create_dir_all(temp.path().join("openspec/changes/optional-empty"))
            .expect("empty optional directory");
        let planned = serde_json::json!([{
            "id": "optional-empty",
            "capability": "optional-empty-capability",
            "dependencies": [],
            "status": "planned"
        }]);
        assert_eq!(
            optional_refusal(temp.path(), planned.clone()),
            Some(serde_json::json!("optional-change-invalid"))
        );
        write_optional_change(
            temp.path(),
            "openspec/changes/optional-empty",
            "optional-empty-capability",
        );
        assert_eq!(optional_refusal(temp.path(), planned), None);
    }

    #[test]
    fn an_implemented_optional_change_needs_its_one_archive_and_no_active_directory() {
        let temp = fixture();
        let archive = "openspec/changes/archive/2026-11-14-optional-done";
        let implemented = serde_json::json!([{
            "id": "optional-done",
            "capability": "optional-done-capability",
            "dependencies": [],
            "status": "implemented",
            "archivePath": archive
        }]);
        assert_eq!(
            optional_refusal(temp.path(), implemented.clone()),
            Some(serde_json::json!("optional-change-invalid")),
            "a missing archive is refused"
        );
        write_optional_change(temp.path(), archive, "optional-done-capability");
        assert_eq!(optional_refusal(temp.path(), implemented.clone()), None);
        write_optional_change(
            temp.path(),
            "openspec/changes/optional-done",
            "optional-done-capability",
        );
        assert_eq!(
            optional_refusal(temp.path(), implemented),
            Some(serde_json::json!("optional-change-invalid")),
            "a leftover active directory is refused"
        );
    }

    #[test]
    fn optional_dependency_cycles_and_reserved_names_are_refused() {
        let temp = fixture();
        for (id, capability) in [
            ("optional-a", "optional-a-cap"),
            ("optional-b", "optional-b-cap"),
        ] {
            write_optional_change(temp.path(), &format!("openspec/changes/{id}"), capability);
        }
        let change = |id: &str, capability: &str, dependency: &str| {
            serde_json::json!({
                "id": id,
                "capability": capability,
                "dependencies": [dependency],
                "status": "planned"
            })
        };
        assert_eq!(
            optional_refusal(
                temp.path(),
                serde_json::json!([
                    change("optional-a", "optional-a-cap", "optional-b"),
                    change("optional-b", "optional-b-cap", "optional-a")
                ])
            ),
            Some(serde_json::json!("optional-inventory-invalid"))
        );
        assert_eq!(
            optional_refusal(
                temp.path(),
                serde_json::json!([
                    change("optional-a", "optional-a-cap", "optional-b"),
                    change("optional-b", "optional-b-cap", "active-change")
                ])
            ),
            None,
            "an acyclic chain ending in required work is accepted"
        );
        assert_eq!(
            optional_refusal(
                temp.path(),
                serde_json::json!([change("optional-a", "result-cache", "active-change")])
            ),
            Some(serde_json::json!("optional-inventory-invalid"))
        );
    }

    /// The plan validator refuses any dependency outside the plan, so a
    /// required change can never wait on an optional experiment.
    #[test]
    fn a_required_change_may_not_depend_on_an_optional_experiment() {
        let temp = fixture();
        write_optional_change(temp.path(), "openspec/changes/optional-a", "optional-a-cap");
        let plan_path = temp.path().join("docs/plan.json");
        let mut plan: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&plan_path).expect("fixture plan"))
                .expect("fixture plan JSON");
        plan["changes"][0]["dependencies"] = serde_json::json!(["optional-a"]);
        std::fs::write(&plan_path, serde_json::to_vec(&plan).expect("plan JSON"))
            .expect("rewritten plan");
        assert_eq!(
            optional_refusal(
                temp.path(),
                serde_json::json!([{
                    "id": "optional-a",
                    "capability": "optional-a-cap",
                    "dependencies": [],
                    "status": "planned"
                }])
            ),
            Some(serde_json::json!("plan-invalid"))
        );
    }

    #[test]
    fn unknown_active_change_is_not_silently_treated_as_optional() {
        let temp = fixture();
        std::fs::create_dir_all(temp.path().join("openspec/changes/unregistered"))
            .expect("unregistered change directory");

        let (value, valid) = project_fixture(temp.path());

        assert!(!valid);
        assert!(
            value["diagnostics"]
                .as_array()
                .expect("diagnostics")
                .iter()
                .any(|diagnostic| diagnostic["code"] == "unregistered-change")
        );
    }

    #[test]
    fn repeated_discovery_is_deterministic_and_source_bound() {
        let temp = fixture();
        let (first, first_valid) = project_fixture(temp.path());
        let (second, second_valid) = project_fixture(temp.path());
        assert!(first_valid, "first projection should be valid");
        assert!(second_valid, "second projection should be valid");
        assert_eq!(first, second);
        assert_eq!(first["version"], 3);
        let slice = &first["slices"][0];
        assert_eq!(slice["readiness"], "ready-for-external-intake");
        assert_eq!(slice["accepted"], false);
        assert!(slice["acceptanceReceipt"].is_null());
        assert_eq!(slice["capability"], "active-change-capability");
        assert_eq!(slice["sourceFiles"].as_array().map(Vec::len), Some(6));
    }

    #[test]
    fn checked_checkbox_changes_identity_without_issuing_acceptance() {
        let temp = fixture();
        let (before, before_valid) = project_fixture(temp.path());
        assert!(before_valid);
        let task_path = temp.path().join("openspec/changes/active-change/tasks.md");
        let tasks = std::fs::read_to_string(&task_path)
            .expect("tasks")
            .replace("- [ ] 1.2", "- [x] 1.2");
        std::fs::write(task_path, tasks).expect("edit task status");
        let (after, after_valid) = project_fixture(temp.path());
        assert!(after_valid);
        assert_ne!(
            before["slices"][1]["workVersion"],
            after["slices"][1]["workVersion"]
        );
        assert_eq!(after["slices"][1]["repositoryCheckbox"], "checked");
        assert_eq!(after["slices"][1]["accepted"], false);
        assert!(after["slices"][1]["acceptanceReceipt"].is_null());
    }

    #[test]
    fn specification_and_profile_edits_invalidate_the_slice_version() {
        let temp = fixture();
        let (before_spec, before_spec_valid) = project_fixture(temp.path());
        assert!(before_spec_valid);
        let spec_path = temp
            .path()
            .join("openspec/changes/active-change/specs/active-change-spec/spec.md");
        let spec = std::fs::read_to_string(&spec_path).expect("specification");
        std::fs::write(
            &spec_path,
            spec.replace(
                "The example behavior is versioned.",
                "The example behavior changes.",
            ),
        )
        .expect("edit specification");
        let (after_spec, after_spec_valid) = project_fixture(temp.path());
        assert!(after_spec_valid);
        assert_ne!(
            before_spec["slices"][0]["workVersion"],
            after_spec["slices"][0]["workVersion"]
        );
        assert_ne!(
            before_spec["slices"][0]["sourceFiles"],
            after_spec["slices"][0]["sourceFiles"]
        );

        let toolchain_path = temp.path().join("rust-toolchain.toml");
        let toolchain = std::fs::read_to_string(&toolchain_path).expect("toolchain pin");
        let changed_toolchain = toolchain.replacen("channel = \"", "channel = \"fixture-", 1);
        std::fs::write(toolchain_path, changed_toolchain).expect("edit toolchain identity");
        let (after_profile, after_profile_valid) = project_fixture(temp.path());
        assert!(after_profile_valid);
        assert_ne!(
            after_spec["slices"][0]["workVersion"],
            after_profile["slices"][0]["workVersion"]
        );
        assert_ne!(
            after_spec["slices"][0]["profileSha256"],
            after_profile["slices"][0]["profileSha256"]
        );
    }

    #[test]
    fn partial_and_blocked_work_do_not_hide_independent_ready_work() {
        let temp = fixture();
        write_package(
            temp.path(),
            "blocked-change",
            "planned",
            &[("active-change", "1.1")],
            false,
            &[],
        );
        write_plan(
            temp.path(),
            "active",
            &[
                change("active-change", "in_progress", &[], None),
                change("blocked-change", "planned", &["active-change"], None),
            ],
        );
        let (value, valid) = project_fixture(temp.path());
        assert!(valid);
        let slices = value["slices"].as_array().expect("projected slices");
        assert_eq!(slices.len(), 4);
        assert!(slices.iter().any(|slice| {
            slice["change"] == "active-change" && slice["readiness"] == "ready-for-external-intake"
        }));
        assert!(slices.iter().any(|slice| {
            slice["change"] == "blocked-change"
                && slice["readiness"] == "blocked-prerequisite-receipt-unavailable"
        }));
        assert!(slices.iter().all(|slice| slice["accepted"] == false));
    }

    #[test]
    fn prerequisite_source_drift_invalidates_direct_and_transitive_work() {
        let temp = fixture();
        let root = temp.path();
        let archived = "openspec/changes/archive/2026-11-13-released-change";
        write_package(root, "released-change", "implemented", &[], true, &[]);
        write(
            root,
            "openspec/specs/released-change-capability/spec.md",
            BASELINE_SPEC,
        );
        write_package(
            root,
            "first-change",
            "planned",
            &[("released-change", "1.1")],
            false,
            &[],
        );
        write_package(
            root,
            "later-change",
            "planned",
            &[("first-change", "1.1")],
            false,
            &[],
        );
        write_plan(
            root,
            "active",
            &[
                change("later-change", "planned", &["first-change"], None),
                change("first-change", "planned", &["released-change"], None),
                change("active-change", "in_progress", &[], None),
                change(
                    "released-change",
                    "implemented",
                    &[],
                    Some(archived.to_owned()),
                ),
            ],
        );
        let (before, is_valid) = project_fixture(root);
        assert!(is_valid, "before: {before}");
        let path = root.join(archived).join("tasks.md");
        let tasks = std::fs::read_to_string(&path).expect("archived tasks");
        std::fs::write(
            path,
            tasks.replace("first mapped behavior", "updated behavior"),
        )
        .expect("update archived prerequisite");
        let (after, is_valid) = project_fixture(root);
        assert!(is_valid, "after: {after}");
        assert_ne!(
            first_slice(&before, "first-change")["prerequisites"][0]["expectedWorkVersion"],
            first_slice(&after, "first-change")["prerequisites"][0]["expectedWorkVersion"]
        );
        for id in ["first-change", "later-change"] {
            let revised = first_slice(&after, id);
            assert_ne!(
                first_slice(&before, id)["workVersion"],
                revised["workVersion"],
                "{id}"
            );
            assert_eq!(
                revised["readiness"],
                "blocked-prerequisite-receipt-unavailable"
            );
            assert!(revised["acceptanceReceipt"].is_null());
        }
        assert_eq!(
            first_slice(&after, "later-change")["prerequisites"][0]["expectedWorkVersion"],
            first_slice(&after, "first-change")["workVersion"]
        );
        assert_eq!(
            first_slice(&before, "active-change"),
            first_slice(&after, "active-change")
        );
    }

    fn first_slice<'a>(projection: &'a serde_json::Value, change: &str) -> &'a serde_json::Value {
        projection["slices"]
            .as_array()
            .expect("slices")
            .iter()
            .find(|slice| slice["change"] == change && slice["task"] == "1.1")
            .expect("first work slice")
    }

    #[test]
    fn archive_history_does_not_become_new_work() {
        let temp = fixture();
        let archive_path = "openspec/changes/archive/2026-11-13-active-change";
        let current = temp.path().join("openspec/changes/active-change");
        let archive = temp.path().join(archive_path);
        let tasks_path = current.join("tasks.md");
        let tasks = std::fs::read_to_string(&tasks_path).expect("active tasks");
        std::fs::write(&tasks_path, tasks.replace("- [ ] 1.2", "- [x] 1.2"))
            .expect("complete archived tasks");
        std::fs::create_dir_all(archive.parent().expect("archive parent"))
            .expect("archive parent directory");
        std::fs::rename(current, archive).expect("archive package fixture");
        let archive_path = Some(archive_path.to_owned());
        write_plan(
            temp.path(),
            "complete",
            &[change("active-change", "implemented", &[], archive_path)],
        );
        let (value, valid) = project_fixture(temp.path());
        assert!(valid);
        assert_eq!(value["slices"].as_array().map(Vec::len), Some(0));
        assert_eq!(value["changes"][0]["sourceStatus"], "historical-baseline");
        assert_eq!(value["acceptance"]["status"], "unavailable");
        let archived = value["baselineHistory"]["archivedChanges"]
            .as_array()
            .expect("archived change history");
        assert_eq!(archived.len(), 1);
        assert_eq!(
            archived[0]["taskIdentities"].as_array().map(Vec::len),
            Some(2)
        );
        assert_eq!(
            archived[0]["taskFileSha256"],
            value["changes"][0]["taskFileSha256"]
        );
        let baseline = &value["baselineHistory"]["capabilitySpecifications"];
        assert_eq!(baseline.as_array().map(Vec::len), Some(1));
        assert_eq!(baseline[0]["capability"], "active-change-capability");
        assert_eq!(
            baseline[0]["obligationIds"].as_array().map(Vec::len),
            Some(2)
        );
    }

    fn historical_twelve_change_fixture() -> tempfile::TempDir {
        let temp = tempfile::tempdir().expect("historical fixture root");
        let root = temp.path();
        let source_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        for relative in [
            "Cargo.toml",
            "Cargo.lock",
            "docs/rats-integration.md",
            "flake.lock",
            "flake.nix",
            "rust-toolchain.toml",
            "scripts/check-planning.mjs",
            "scripts/loop-state.mjs",
            "scripts/test-candidate-gates.mjs",
            "scripts/verify-core-dependency.mjs",
            "scripts/verify-installed-package.mjs",
            "scripts/verify-native-ui.mjs",
        ] {
            let source = source_root.join(relative);
            write(
                root,
                relative,
                &std::fs::read(source).expect("profile source"),
            );
        }
        let mut changes = Vec::with_capacity(12);
        for index in 0..12 {
            let id = format!("historical-{index:02}");
            let capability = format!("historical-capability-{index:02}");
            let archive_path = format!("openspec/changes/archive/2026-11-13-{id}");
            write_package(root, &id, "implemented", &[], true, &[]);
            write(
                root,
                &format!("openspec/specs/{capability}/spec.md"),
                format!("## Requirements\n\n### Requirement: Retained {index}\nThe historical capability remains represented.\n\n#### Scenario: Read {index}\n- **WHEN** inventory is read\n- **THEN** its identity remains historical\n").as_bytes(),
            );
            let mut entry = change(&id, "implemented", &[], Some(archive_path));
            entry["capability"] = serde_json::json!(capability);
            changes.push(entry);
        }
        write_plan(root, "complete", &changes);
        write_empty_optional_inventory(root);
        temp
    }

    fn assert_baseline_history(root: &std::path::Path, value: &serde_json::Value) {
        let baselines = value["baselineHistory"]["capabilitySpecifications"]
            .as_array()
            .expect("capability baseline history");
        let obligations = value["baselineObligations"]
            .as_array()
            .expect("baseline obligations");
        assert_eq!(baselines.len(), 12);
        assert_eq!(obligations.len(), 24);
        let mut source_ids = std::collections::BTreeSet::new();
        for obligation in obligations {
            assert!(source_ids.insert(obligation["id"].as_str().expect("obligation id")));
        }
        let mut mapped_ids = std::collections::BTreeSet::new();
        for baseline in baselines {
            let ids = baseline["obligationIds"].as_array().expect("baseline IDs");
            assert_eq!(ids.len(), 2);
            let path = baseline["sourcePath"].as_str().expect("baseline path");
            let bytes = std::fs::read(root.join(path)).expect("baseline source bytes");
            let digest = super::super::source::hex(&sha2::Sha256::digest(bytes));
            assert_eq!(baseline["sourceSha256"], digest);
            for id in ids {
                let id = id.as_str().expect("baseline obligation ID");
                assert!(mapped_ids.insert(id));
                let obligation = obligations
                    .iter()
                    .find(|obligation| obligation["id"] == id)
                    .expect("baseline obligation definition");
                assert_eq!(obligation["sourcePath"], path);
                assert_eq!(obligation["sourceSha256"], digest);
            }
        }
        assert_eq!(mapped_ids.len(), obligations.len());
    }

    fn assert_archived_history(root: &std::path::Path, value: &serde_json::Value) {
        let history = value["baselineHistory"]["archivedChanges"]
            .as_array()
            .expect("archived change history");
        let changes = value["changes"].as_array().expect("projected changes");
        assert_eq!(history.len(), 12);
        let mut task_identities = std::collections::BTreeSet::new();
        let mut obligation_ids = std::collections::BTreeSet::new();
        for entry in history {
            assert_eq!(entry["taskIdentities"].as_array().map(Vec::len), Some(2));
            assert_eq!(entry["obligationIds"].as_array().map(Vec::len), Some(4));
            let task_path = root
                .join(entry["sourcePath"].as_str().expect("archive path"))
                .join("tasks.md");
            let task_source = std::fs::read(task_path).expect("archived task source");
            let digest = super::super::source::hex(&sha2::Sha256::digest(task_source));
            assert_eq!(entry["taskFileSha256"], digest);
            for task in entry["taskIdentities"].as_array().expect("task identities") {
                assert!(
                    task_identities.insert(
                        task["identitySha256"]
                            .as_str()
                            .expect("task identity digest")
                    )
                );
                assert_eq!(task["versionSha256"].as_str().map(str::len), Some(64));
            }
            for id in entry["obligationIds"]
                .as_array()
                .expect("change obligation IDs")
            {
                assert!(obligation_ids.insert(id.as_str().expect("obligation ID")));
            }
            let package = changes
                .iter()
                .find(|package| package["change"]["id"] == entry["change"])
                .expect("archived package projection");
            let package_ids = package["obligations"]
                .as_array()
                .expect("archived package obligations")
                .iter()
                .map(|obligation| obligation["id"].as_str().expect("package obligation ID"))
                .collect::<Vec<_>>();
            let history_ids = entry["obligationIds"]
                .as_array()
                .expect("archived history obligation IDs")
                .iter()
                .map(|id| id.as_str().expect("history obligation ID"))
                .collect::<Vec<_>>();
            assert_eq!(history_ids, package_ids);
        }
        assert_eq!(task_identities.len(), 24);
        assert_eq!(obligation_ids.len(), 48);
    }

    #[test]
    fn historical_twelve_change_fixture_retains_all_baselines_without_ready_work() {
        let temp = historical_twelve_change_fixture();
        let root = temp.path();
        let (value, valid) = project_fixture(root);
        assert!(valid);
        assert_eq!(value["changes"].as_array().map(Vec::len), Some(12));
        assert_eq!(value["slices"].as_array().map(Vec::len), Some(0));
        assert!(
            value["changes"]
                .as_array()
                .unwrap()
                .iter()
                .all(|change| { change["sourceStatus"] == "historical-baseline" })
        );
        assert_baseline_history(root, &value);
        assert_archived_history(root, &value);
        let (repeat, repeat_valid) = project_fixture(root);
        assert!(repeat_valid);
        assert_eq!(value["baselineHistory"], repeat["baselineHistory"]);
    }

    #[test]
    fn changing_an_archived_task_invalidates_its_identity_without_ready_work() {
        let temp = historical_twelve_change_fixture();
        let root = temp.path();
        let (before, before_valid) = project_fixture(root);
        assert!(before_valid);
        let before_change = &before["baselineHistory"]["archivedChanges"][0];
        let source_path = before_change["sourcePath"].as_str().expect("archive path");
        let task_path = root.join(source_path).join("tasks.md");
        let source = std::fs::read_to_string(&task_path).expect("archived task source");
        std::fs::write(
            &task_path,
            source.replace(
                "Retain first mapped behavior.",
                "Revised first mapped behavior.",
            ),
        )
        .expect("update archived task source");
        let (after, after_valid) = project_fixture(root);
        assert!(after_valid);
        assert_eq!(after["slices"].as_array().map(Vec::len), Some(0));
        let after_change = after["baselineHistory"]["archivedChanges"]
            .as_array()
            .expect("archived history")
            .iter()
            .find(|entry| entry["change"] == before_change["change"])
            .expect("reprojected archived change");
        assert_ne!(
            before_change["taskFileSha256"],
            after_change["taskFileSha256"]
        );
        assert_ne!(
            before_change["taskIdentities"][0]["versionSha256"],
            after_change["taskIdentities"][0]["versionSha256"]
        );
    }

    #[test]
    fn changing_a_baseline_spec_invalidates_its_obligation_version() {
        let temp = fixture();
        let (before, before_valid) = project_fixture(temp.path());
        assert!(before_valid);
        let path = temp
            .path()
            .join("openspec/specs/active-change-capability/spec.md");
        let source = std::fs::read_to_string(&path).expect("baseline specification");
        std::fs::write(
            &path,
            source.replace(
                "The baseline remains represented.",
                "The baseline is revised.",
            ),
        )
        .expect("update baseline specification");
        let (after, after_valid) = project_fixture(temp.path());
        assert!(after_valid);
        assert_eq!(before["slices"].as_array().map(Vec::len), Some(2));
        assert_ne!(
            before["baselineObligations"][0]["sourceSha256"],
            after["baselineObligations"][0]["sourceSha256"]
        );
        assert_ne!(
            before["baselineObligations"][0]["versionSha256"],
            after["baselineObligations"][0]["versionSha256"]
        );
        assert_ne!(
            before["baselineHistory"]["capabilitySpecifications"],
            after["baselineHistory"]["capabilitySpecifications"]
        );
    }

    #[test]
    fn dependency_cycles_are_rejected_before_work_emission() {
        let temp = fixture();
        write_package(temp.path(), "other-change", "planned", &[], false, &[]);
        write_plan(
            temp.path(),
            "active",
            &[
                change("active-change", "in_progress", &["other-change"], None),
                change("other-change", "planned", &["active-change"], None),
            ],
        );
        let (value, valid) = project_fixture(temp.path());
        assert!(!valid);
        assert_eq!(value["status"], "invalid");
        assert_eq!(value["slices"].as_array().map(Vec::len), Some(0));
        assert_eq!(value["diagnostics"][0]["code"], "plan-invalid");
    }
}

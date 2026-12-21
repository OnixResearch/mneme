use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use sha2::Digest as _;

pub(super) const MAX_GATE_COUNT: usize = 12;
const GATE_TIMEOUT_MS: u64 = 1_800_000;
const MAX_GATE_OUTPUT_BYTES: u64 = 4 * 1024 * 1024;
const CONTROLLER_GATE_COUNT: usize = 10;
const CANDIDATE_GATE_COUNT: usize = 2;
const PROFILE_SOURCE_PATHS: &[&str] = &[
    "Cargo.lock",
    "Cargo.toml",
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
];

const ADMITTED_GATES: &[(&str, &[&str])] = &[
    ("specifications", &["node", "scripts/check-planning.mjs"]),
    (
        "format",
        &[
            "cargo",
            "fmt",
            "-p",
            "mneme-notes",
            "-p",
            "mneme-build-info",
            "-p",
            "mneme-app",
            "-p",
            "mneme-desktop",
            "-p",
            "mneme-eval",
            "-p",
            "mneme-cli",
            "-p",
            "mneme-tablet",
            "--",
            "--check",
        ],
    ),
    (
        "clippy",
        &[
            "cargo",
            "clippy",
            "--locked",
            "--workspace",
            "--all-targets",
            "--all-features",
            "--",
            "-D",
            "warnings",
        ],
    ),
    (
        "tests",
        &[
            "cargo",
            "test",
            "--locked",
            "--workspace",
            "--all-targets",
            "--all-features",
        ],
    ),
    (
        "doctests",
        &[
            "cargo",
            "test",
            "--locked",
            "--workspace",
            "--doc",
            "--all-features",
        ],
    ),
    (
        "headless-engine-checks",
        &["node", "scripts/verify-core-dependency.mjs", "checks"],
    ),
    (
        "kernel-proofs",
        &["node", "scripts/verify-core-dependency.mjs", "proofs"],
    ),
    ("acceptance", &["just", "acceptance"]),
    ("nix-package", &["nix", "build", "--no-link", ".#default"]),
    (
        "nix-checks",
        &["nix", "flake", "check", "--no-write-lock-file"],
    ),
    ("native-ui", &["node", "scripts/verify-native-ui.mjs"]),
    (
        "installed-package",
        &["node", "scripts/verify-installed-package.mjs"],
    ),
];

const BOOTSTRAP_GATES: &[&str] = &["specifications", "format", "clippy", "tests", "doctests"];
const SLICE_GATES: &[&str] = &[
    "specifications",
    "format",
    "clippy",
    "tests",
    "doctests",
    "headless-engine-checks",
    "kernel-proofs",
    "native-ui",
    "installed-package",
];

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum VerificationMode {
    Bootstrap,
    Slice,
    FullProduct,
}

impl VerificationMode {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Bootstrap => "mneme.bootstrap.v1",
            Self::Slice => "mneme.slice.v1",
            Self::FullProduct => "mneme.full-product.v1",
        }
    }

    fn selected_gates(self) -> &'static [&'static str] {
        match self {
            Self::Bootstrap => BOOTSTRAP_GATES,
            Self::Slice => SLICE_GATES,
            Self::FullProduct => &[
                "specifications",
                "format",
                "clippy",
                "tests",
                "doctests",
                "headless-engine-checks",
                "kernel-proofs",
                "acceptance",
                "nix-package",
                "nix-checks",
                "native-ui",
                "installed-package",
            ],
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Gate {
    pub(crate) id: String,
    pub(crate) argv: Vec<String>,
    pub(crate) timeout_ms: u64,
    pub(crate) max_output_bytes: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SourceBinding {
    pub(crate) path: String,
    pub(crate) sha256: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SourceIdentities {
    pub(crate) engine_revision: String,
    pub(crate) rats_revision: String,
    pub(crate) rats_nar_hash: String,
    pub(crate) iced_revision: String,
    pub(crate) rust_toolchain: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VerificationContract {
    pub(crate) schema: String,
    pub(crate) version: u32,
    pub(crate) id: String,
    pub(crate) name: VerificationMode,
    #[serde(rename = "profileDigest")]
    pub(crate) digest: String,
    pub(crate) source_bindings: Vec<SourceBinding>,
    pub(crate) source_identities: SourceIdentities,
    pub(crate) gates: Vec<Gate>,
    pub(crate) proof_job: Option<Gate>,
    pub(crate) authority: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Payload<'a> {
    schema: &'a str,
    version: u32,
    id: &'a str,
    name: VerificationMode,
    source_bindings: &'a [SourceBinding],
    source_identities: &'a SourceIdentities,
    gates: &'a [Gate],
    proof_job: &'a Option<Gate>,
    authority: &'a str,
}

pub(crate) fn build(
    root: &std::path::Path,
    name: VerificationMode,
) -> Result<VerificationContract, String> {
    let gate_source =
        super::source::read_repo_text(root, "scripts/loop-state.mjs", 2 * 1024 * 1024)?;
    let discovered = parse_gate_catalog(&gate_source.0)?;
    validate_admitted_gate_catalog(&discovered)?;

    let mut source_bindings = Vec::with_capacity(PROFILE_SOURCE_PATHS.len());
    let mut source_text = Vec::with_capacity(PROFILE_SOURCE_PATHS.len());
    for path in PROFILE_SOURCE_PATHS {
        let (text, bytes) = super::source::read_repo_text(root, path, 16 * 1024 * 1024)?;
        source_bindings.push(SourceBinding {
            path: (*path).to_owned(),
            sha256: super::source::inventory_bytes(&bytes, path)?,
        });
        source_text.push((*path, text));
    }
    let source_identities = extract_source_identities(&source_text)?;
    let selected = name
        .selected_gates()
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    let gates = discovered
        .into_iter()
        .filter(|gate| selected.contains(gate.id.as_str()))
        .collect::<Vec<_>>();
    if gates.len() != selected.len() {
        return Err(format!(
            "profile {} refers to a missing admitted gate",
            name.id()
        ));
    }
    let proof_job = gates
        .iter()
        .find(|gate| gate.id == "kernel-proofs")
        .cloned();
    if name != VerificationMode::Bootstrap && proof_job.is_none() {
        return Err(format!(
            "profile {} omits its required kernel-proof job",
            name.id()
        ));
    }
    let mut profile = VerificationContract {
        schema: "mneme.verification-profile".to_owned(),
        version: 1,
        id: name.id().to_owned(),
        name,
        digest: String::new(),
        source_bindings,
        source_identities,
        gates,
        proof_job,
        authority: "local-observation-only".to_owned(),
    };
    profile.digest = digest(&profile)?;
    Ok(profile)
}

pub(crate) fn parse(bytes: &[u8]) -> Result<VerificationContract, String> {
    if bytes.len() > 1024 * 1024 {
        return Err("verification profile exceeds 1 MiB".to_owned());
    }
    let profile: VerificationContract = serde_json::from_slice(bytes)
        .map_err(|error| format!("verification profile JSON: {error}"))?;
    validate(&profile)?;
    Ok(profile)
}

pub(crate) fn validate(profile: &VerificationContract) -> Result<(), String> {
    if profile.schema != "mneme.verification-profile"
        || profile.version != 1
        || profile.id != profile.name.id()
        || profile.authority != "local-observation-only"
    {
        return Err(
            "verification profile schema, identity, or authority boundary is invalid".to_owned(),
        );
    }
    if profile.source_bindings.len() != PROFILE_SOURCE_PATHS.len()
        || profile
            .source_bindings
            .iter()
            .zip(PROFILE_SOURCE_PATHS)
            .any(|(binding, expected)| {
                binding.path != *expected || !super::source::is_hex_digest(&binding.sha256, 64)
            })
    {
        return Err(
            "verification profile source bindings are incomplete, unordered, or invalid".to_owned(),
        );
    }
    validate_source_identities(&profile.source_identities)?;

    let discovered = admitted_gates();
    let selected = profile.name.selected_gates();
    let expected = discovered
        .into_iter()
        .filter(|gate| selected.contains(&gate.id.as_str()))
        .collect::<Vec<_>>();
    if profile.gates != expected {
        return Err(
            "verification profile gate commands or limits differ from the admitted profile"
                .to_owned(),
        );
    }
    let expected_proof = expected
        .iter()
        .find(|gate| gate.id == "kernel-proofs")
        .cloned();
    if profile.proof_job != expected_proof {
        return Err(
            "verification profile proof job does not exactly match the admitted kernel-proof gate"
                .to_owned(),
        );
    }
    if profile.name != VerificationMode::Bootstrap && profile.proof_job.is_none() {
        return Err("non-bootstrap profile must contain the explicit kernel-proof job".to_owned());
    }
    if profile.name == VerificationMode::FullProduct && profile.gates.len() != MAX_GATE_COUNT {
        return Err("full-product profile must contain all twelve admitted gates".to_owned());
    }
    if !super::source::is_hex_digest(&profile.digest, 64) || profile.digest != digest(profile)? {
        return Err("verification profile digest does not match its exact contents".to_owned());
    }
    Ok(())
}

pub(crate) fn validate_candidate_inputs(
    root: &std::path::Path,
    admitted: &VerificationContract,
) -> Result<(), String> {
    validate(admitted)?;
    let current = build(root, admitted.name)?;
    if current.source_bindings != admitted.source_bindings
        || current.source_identities != admitted.source_identities
        || current.gates != admitted.gates
        || current.proof_job != admitted.proof_job
        || current.digest != admitted.digest
    {
        return Err("candidate lockfiles, toolchain, Rats/Iced pins, or verification profile differ from the externally pinned profile".to_owned());
    }
    Ok(())
}

pub(crate) fn digest(profile: &VerificationContract) -> Result<String, String> {
    let payload = Payload {
        schema: &profile.schema,
        version: profile.version,
        id: &profile.id,
        name: profile.name,
        source_bindings: &profile.source_bindings,
        source_identities: &profile.source_identities,
        gates: &profile.gates,
        proof_job: &profile.proof_job,
        authority: &profile.authority,
    };
    let canonical = serde_json::to_vec(&payload).map_err(|error| error.to_string())?;
    Ok(super::source::hex(&sha2::Sha256::digest(canonical)))
}

fn parse_gate_catalog(source_text: &str) -> Result<Vec<Gate>, String> {
    let format_scope = parse_workspace_packages(source_text)?
        .into_iter()
        .flat_map(|package| ["-p".to_owned(), package])
        .collect::<Vec<_>>();
    let mut gates = parse_gate_section(
        source_text,
        "const gates = [",
        CONTROLLER_GATE_COUNT,
        &format_scope,
    )?;
    gates.extend(parse_gate_section(
        source_text,
        "const candidateGates = [",
        CANDIDATE_GATE_COUNT,
        &format_scope,
    )?);
    if gates.len() != MAX_GATE_COUNT {
        return Err(format!(
            "profile catalog must declare exactly {MAX_GATE_COUNT} gates"
        ));
    }
    Ok(gates)
}

fn parse_gate_section(
    source_text: &str,
    start_marker: &str,
    expected_count: usize,
    format_scope: &[String],
) -> Result<Vec<Gate>, String> {
    if source_text.matches(start_marker).count() != 1 {
        return Err(format!(
            "loop-state source must declare one {start_marker:?} array"
        ));
    }
    let start = source_text
        .find(start_marker)
        .ok_or_else(|| format!("loop-state {start_marker:?} array is missing"))?
        + start_marker.len();
    let mut has_found_end_marker = false;
    let mut gates = Vec::with_capacity(expected_count);
    for line in source_text[start..].lines() {
        let line = line.trim();
        if line.starts_with("].map(([id, argv])") {
            has_found_end_marker = true;
            break;
        }
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let (id, mut argv) = parse_gate_entry(line)?;
        if id == "format" {
            let spread = argv
                .iter()
                .position(|argument| argument == "...formatScope")
                .ok_or_else(|| "format gate must expand the controller's formatScope".to_owned())?;
            argv.splice(spread..=spread, format_scope.iter().cloned());
        }
        if gates.len() >= expected_count {
            return Err(format!(
                "gate section exceeds its {expected_count}-gate bound"
            ));
        }
        gates.push(Gate {
            id,
            argv,
            timeout_ms: GATE_TIMEOUT_MS,
            max_output_bytes: MAX_GATE_OUTPUT_BYTES,
        });
    }
    if !has_found_end_marker || gates.len() != expected_count {
        return Err(format!(
            "gate section must declare exactly {expected_count} gates"
        ));
    }
    Ok(gates)
}

fn parse_workspace_packages(source_text: &str) -> Result<Vec<String>, String> {
    let marker = "const workspacePackages = [";
    if source_text.matches(marker).count() != 1 {
        return Err(
            "loop-state source must declare exactly one workspacePackages array".to_owned(),
        );
    }
    let start = source_text
        .find(marker)
        .ok_or_else(|| "loop-state workspace package list is missing".to_owned())?
        + marker.len();
    let end = source_text[start..]
        .find("];")
        .map(|offset| start + offset)
        .ok_or_else(|| "loop-state workspace package list is unterminated".to_owned())?;
    let text = &source_text[start..end];
    let mut packages = Vec::with_capacity(REVIEWED_FORMAT_PACKAGES.len());
    for line in text.lines() {
        let mut cursor = 0_usize;
        let line = line.trim();
        while cursor < line.len() {
            skip_spaces(line, &mut cursor);
            if cursor == line.len() {
                break;
            }
            let package = parse_single_quoted(line, &mut cursor)?;
            if packages.len() >= REVIEWED_FORMAT_PACKAGES.len() {
                return Err("workspacePackages differs from the reviewed format scope".to_owned());
            }
            packages.push(package);
            skip_spaces(line, &mut cursor);
            if line.as_bytes().get(cursor) == Some(&b',') {
                cursor += 1;
            } else if cursor != line.len() {
                return Err("invalid workspacePackages syntax".to_owned());
            }
        }
    }
    if packages != REVIEWED_FORMAT_PACKAGES {
        return Err("workspacePackages differs from the reviewed format scope".to_owned());
    }
    Ok(packages)
}

/// The workspace members the format gate names, in the controller's order.
const REVIEWED_FORMAT_PACKAGES: [&str; 7] = [
    "mneme-notes",
    "mneme-build-info",
    "mneme-app",
    "mneme-desktop",
    "mneme-eval",
    "mneme-cli",
    "mneme-tablet",
];

fn parse_gate_entry(line: &str) -> Result<(String, Vec<String>), String> {
    let mut cursor = 0_usize;
    expect_bytes(line, &mut cursor, b"[")?;
    let id = parse_single_quoted(line, &mut cursor)?;
    expect_bytes(line, &mut cursor, b", [")?;
    let mut argv = Vec::with_capacity(128);
    loop {
        skip_spaces(line, &mut cursor);
        let argument = if line[cursor..].starts_with("...formatScope") {
            cursor += "...formatScope".len();
            "...formatScope".to_owned()
        } else {
            parse_single_quoted(line, &mut cursor)?
        };
        if argv.len() >= 128 {
            return Err("gate argv exceeds 128 entries".to_owned());
        }
        argv.push(argument);
        skip_spaces(line, &mut cursor);
        match line.as_bytes().get(cursor) {
            Some(b',') => {
                cursor += 1;
                skip_spaces(line, &mut cursor);
            }
            Some(b']') => break,
            _ => return Err(format!("invalid admitted gate argv syntax: {line}")),
        }
    }
    expect_bytes(line, &mut cursor, b"]]")?;
    if line.as_bytes().get(cursor) == Some(&b',') {
        cursor += 1;
    }
    skip_spaces(line, &mut cursor);
    if cursor != line.len() || argv.is_empty() {
        return Err(format!("invalid admitted gate declaration: {line}"));
    }
    Ok((id, argv))
}

fn parse_single_quoted(line: &str, cursor: &mut usize) -> Result<String, String> {
    skip_spaces(line, cursor);
    if line.as_bytes().get(*cursor) != Some(&b'\'') {
        return Err(format!("expected a single-quoted gate value: {line}"));
    }
    *cursor += 1;
    let start = *cursor;
    while let Some(byte) = line.as_bytes().get(*cursor) {
        if *byte == b'\\' {
            return Err("escaped values are unsupported in the admitted gate catalog".to_owned());
        }
        if *byte == b'\'' {
            let value = line[start..*cursor].to_owned();
            *cursor += 1;
            if value.is_empty() {
                return Err("admitted gate values must be nonempty".to_owned());
            }
            return Ok(value);
        }
        *cursor += 1;
    }
    Err(format!("unterminated single-quoted gate value: {line}"))
}

fn expect_bytes(line: &str, cursor: &mut usize, expected: &[u8]) -> Result<(), String> {
    skip_spaces(line, cursor);
    if line.as_bytes().get(*cursor..*cursor + expected.len()) == Some(expected) {
        *cursor += expected.len();
        Ok(())
    } else {
        Err(format!("invalid admitted gate declaration: {line}"))
    }
}

fn skip_spaces(line: &str, cursor: &mut usize) {
    while line.as_bytes().get(*cursor) == Some(&b' ') {
        *cursor += 1;
    }
}

fn validate_admitted_gate_catalog(gates: &[Gate]) -> Result<(), String> {
    if gates.len() != ADMITTED_GATES.len() {
        return Err(
            "loop-state gate catalog count differs from the adapter's reviewed profile".to_owned(),
        );
    }
    for (actual, (expected_id, expected_argv)) in gates.iter().zip(ADMITTED_GATES) {
        if actual.id != *expected_id
            || actual.argv.iter().map(String::as_str).collect::<Vec<_>>() != *expected_argv
        {
            return Err(format!(
                "loop-state gate {} differs from the adapter's reviewed gate profile",
                actual.id
            ));
        }
    }
    let proof = gates.iter().find(|gate| gate.id == "kernel-proofs");
    if proof
        .is_none_or(|gate| gate.argv != ["node", "scripts/verify-core-dependency.mjs", "proofs"])
    {
        return Err("the explicit kernel-proof gate is missing or altered".to_owned());
    }
    Ok(())
}

fn admitted_gates() -> Vec<Gate> {
    ADMITTED_GATES
        .iter()
        .map(|(id, argv)| Gate {
            id: (*id).to_owned(),
            argv: argv.iter().map(|argument| (*argument).to_owned()).collect(),
            timeout_ms: GATE_TIMEOUT_MS,
            max_output_bytes: MAX_GATE_OUTPUT_BYTES,
        })
        .collect()
}

fn extract_source_identities(texts: &[(&str, String)]) -> Result<SourceIdentities, String> {
    let cargo_manifest = required(texts, "Cargo.toml")?;
    let cargo_lock = required(texts, "Cargo.lock")?;
    let flake = required(texts, "flake.nix")?;
    let toolchain = required(texts, "rust-toolchain.toml")?;
    Ok(SourceIdentities {
        engine_revision: parse_engine_revision(cargo_manifest)?,
        rats_revision: parse_rats_identity(flake)?.0,
        rats_nar_hash: parse_rats_identity(flake)?.1,
        iced_revision: parse_iced_revision(cargo_lock)?,
        rust_toolchain: parse_rust_toolchain(toolchain)?,
    })
}

fn required<'a>(texts: &'a [(&str, String)], path: &str) -> Result<&'a str, String> {
    texts
        .iter()
        .find(|(source_path, _)| *source_path == path)
        .map(|(_, text)| text.as_str())
        .ok_or_else(|| format!("profile source binding {path} is missing"))
}

fn parse_engine_revision(cargo_manifest: &str) -> Result<String, String> {
    let mut revisions = cargo_manifest
        .lines()
        .filter(|line| is_engine_pin(line))
        .map(|line| PinField::REVISION.read(line));
    let revision = unique_engine_revision(&mut revisions)?;
    if !super::source::is_hex_digest(revision, 40) {
        return Err("Cargo.toml mneme-core revision must be a full lowercase Git id".to_owned());
    }
    Ok(revision.to_owned())
}

const ENGINE_PIN_MISMATCH: &str =
    "Cargo.toml must pin one exact mneme-core revision across all engine crates";

fn unique_engine_revision<'a>(
    revisions: &mut impl Iterator<Item = Result<&'a str, String>>,
) -> Result<&'a str, String> {
    let revision = revisions
        .next()
        .transpose()?
        .ok_or_else(|| ENGINE_PIN_MISMATCH.to_owned())?;
    // Read all rows so a malformed pin is diagnosed before disagreement.
    let is_consistent = revisions.try_fold(true, |is_consistent, next| {
        Ok::<_, String>(next? == revision && is_consistent)
    })?;
    if !is_consistent {
        return Err(ENGINE_PIN_MISMATCH.to_owned());
    }
    Ok(revision)
}

fn is_engine_pin(line: &str) -> bool {
    line.contains("git = \"https://github.com/OnixResearch/mneme-core.git\"")
        || line.contains("git = \"ssh://git@github.com/OnixResearch/mneme-core.git\"")
}

fn parse_rats_identity(flake: &str) -> Result<(String, String), String> {
    let mut lines = flake.lines();
    let start = lines
        .find(|line| is_rats_input(line))
        .ok_or_else(|| RATS_PIN_COUNT.to_owned())?;
    if lines.clone().any(is_rats_input) {
        return Err(RATS_PIN_COUNT.to_owned());
    }
    let (revision, nar_hash) = rats_pin_fields(std::iter::once(start).chain(lines).take(12))?;
    if !super::source::is_hex_digest(revision, 40)
        || !nar_hash.starts_with("sha256-")
        || nar_hash.len() > 128
    {
        return Err("flake.nix Rats revision or NAR hash is invalid".to_owned());
    }
    Ok((revision.to_owned(), nar_hash.to_owned()))
}

const RATS_PIN_COUNT: &str = "flake.nix must declare exactly one pinned Rats source";

fn is_rats_input(line: &str) -> bool {
    line.contains("url = \"https://github.com/brittonr/rats.git\"")
        || line.contains("url = \"ssh://git@github.com/brittonr/rats.git\"")
}

fn rats_pin_fields<'a>(lines: impl Iterator<Item = &'a str>) -> Result<(&'a str, &'a str), String> {
    let mut revision = None;
    let mut nar_hash = None;
    for line in lines {
        if line.contains("rev = ") {
            revision = Some(PinField::REVISION.read(line)?);
        }
        if line.contains("narHash = ") {
            nar_hash = Some(PinField::NAR_HASH.read(line)?);
        }
        if line.trim() == "};" {
            break;
        }
    }
    let revision = revision.ok_or_else(|| "flake.nix Rats pin has no revision".to_owned())?;
    let nar_hash = nar_hash.ok_or_else(|| "flake.nix Rats pin has no NAR hash".to_owned())?;
    Ok((revision, nar_hash))
}

fn parse_iced_revision(cargo_lock: &str) -> Result<String, String> {
    let mut locked = None;
    for line in cargo_lock.lines() {
        let line = line.trim();
        let Some(source) = line
            .strip_prefix("source = \"git+https://github.com/ibaryshnikov/iced?rev=")
            .or_else(|| line.strip_prefix("source = \"git+https://github.com/brittonr/iced?rev="))
        else {
            continue;
        };
        let (_, fragment) = source
            .split_once('#')
            .ok_or_else(|| "Cargo.lock Iced source lacks a commit fragment".to_owned())?;
        let revision = fragment
            .strip_suffix('"')
            .filter(|value| super::source::is_hex_digest(value, 40))
            .ok_or_else(|| "Cargo.lock Iced commit must be a full lowercase Git id".to_owned())?;
        // Cargo treats different source URLs as different crate families even at the same commit.
        if locked.is_some_and(|(previous, _revision)| previous != line) {
            return Err("Cargo.lock must pin one exact Iced fork source".to_owned());
        }
        locked = Some((line, revision));
    }
    locked
        .map(|(_source, revision)| revision.to_owned())
        .ok_or_else(|| "Cargo.lock has no pinned Iced fork commit".to_owned())
}

fn parse_rust_toolchain(toolchain: &str) -> Result<String, String> {
    let channel = toolchain
        .lines()
        .find(|line| line.trim_start().starts_with("channel = "))
        .ok_or_else(|| "rust-toolchain.toml has no channel".to_owned())?;
    let channel = PinField::CHANNEL.read(channel)?;
    if channel.is_empty() || channel.len() > 128 {
        return Err("rust-toolchain.toml channel is invalid".to_owned());
    }
    Ok(channel.to_owned())
}

struct PinField(&'static str);

impl PinField {
    const REVISION: Self = Self("rev = ");
    const NAR_HASH: Self = Self("narHash = ");
    const CHANNEL: Self = Self("channel = ");

    fn read(self, line: &str) -> Result<&str, String> {
        let Self(prefix) = self;
        let value = line
            .split_once(prefix)
            .map(|(_, remainder)| remainder.trim())
            .ok_or_else(|| format!("expected {prefix} in source identity"))?;
        value
            .strip_prefix('"')
            .and_then(|text| text.split_once('"').map(|(found, _)| found))
            .ok_or_else(|| format!("expected a quoted value after {prefix}"))
    }
}

fn validate_source_identities(identities: &SourceIdentities) -> Result<(), String> {
    if !super::source::is_hex_digest(&identities.engine_revision, 40)
        || !super::source::is_hex_digest(&identities.rats_revision, 40)
        || !identities.rats_nar_hash.starts_with("sha256-")
        || !super::source::is_hex_digest(&identities.iced_revision, 40)
        || identities.rust_toolchain.trim().is_empty()
    {
        return Err(
            "verification profile has an invalid engine, Rats, Iced, or toolchain identity"
                .to_owned(),
        );
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

    #[test]
    fn equal_commits_in_distinct_forks_do_not_share_a_type_family() {
        let upstream = r#"source = "git+https://github.com/ibaryshnikov/iced?rev=0123456#0123456789abcdef0123456789abcdef01234567""#;
        let patch = r#"source = "git+https://github.com/brittonr/iced?rev=0123456#0123456789abcdef0123456789abcdef01234567""#;
        let mixed = format!("{upstream}\n{patch}\n");
        assert_eq!(
            super::parse_iced_revision(&mixed).err().as_deref(),
            Some("Cargo.lock must pin one exact Iced fork source")
        );
    }

    #[test]
    fn admitted_catalog_keeps_all_twelve_gates_and_kernel_proof_job() {
        let source = std::fs::read_to_string(format!("{ROOT}/scripts/loop-state.mjs"));
        let source = source.expect("current controller source");
        let gates = super::parse_gate_catalog(&source).expect("gate catalog");
        assert_eq!(gates.len(), 12);
        super::validate_admitted_gate_catalog(&gates).expect("exact admitted commands");
        assert_eq!(gates[6].id, "kernel-proofs");
        assert_eq!(
            gates[6].argv,
            ["node", "scripts/verify-core-dependency.mjs", "proofs"]
        );
        assert_eq!(gates[10].id, "native-ui");
        assert_eq!(gates[11].id, "installed-package");
    }

    #[test]
    fn full_product_cannot_drop_a_gate() {
        assert_eq!(
            super::VerificationMode::FullProduct.selected_gates().len(),
            12
        );
        assert!(
            super::VerificationMode::Slice
                .selected_gates()
                .contains(&"kernel-proofs")
        );
        assert!(
            super::VerificationMode::Slice
                .selected_gates()
                .contains(&"native-ui")
        );
        assert!(
            super::VerificationMode::Slice
                .selected_gates()
                .contains(&"installed-package")
        );
        assert!(
            !super::VerificationMode::Bootstrap
                .selected_gates()
                .contains(&"kernel-proofs")
        );
    }
}

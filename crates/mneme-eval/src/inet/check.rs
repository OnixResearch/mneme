//! Request validation and admission of the frozen program's artifacts.

const MAX_REQUEST_BYTES: usize = 16 * 1024 * 1024;
const MAX_REQUEST_ID_BYTES: usize = 128;
const MAX_TOOLCHAIN_BYTES: usize = 512;
const MAX_PATH_BYTES: usize = 4096;
const MAX_ROWS: usize = 8192;
const MAX_SOURCE_BYTES: usize = 1024 * 1024;
const MAX_STREAM_BYTES: usize = 16 * 1024 * 1024;
const MAX_TIMEOUT_MILLIS: u64 = 60_000;
const MAX_FUEL: u64 = 2_097_152;
const MAX_BINARY_BYTES: usize = 512 * 1024 * 1024;
const PROGRAM_PROFILE: &str = "inet-score-7x3-i64/1";
const PROGRAM_REVISION: &str = "mneme-score-7x3/1";
const DOMAIN_REVISION: &str = "score-7x-3y-safe-domain/1";
const DOMAIN_MAXIMUM: i64 = 1_000_000;
const GRAPH_HEADER: &str = "ngraph-ir/0 ngraph-i64/0";

/// The admitted source and graph bytes.
pub(super) struct Admitted {
    pub(super) source_bytes: Vec<u8>,
    pub(super) graph_bytes: Vec<u8>,
}

/// Why a bounded read failed.
pub(super) enum ReadFailure {
    /// The file is larger than its declared limit.
    TooLarge,
    /// The file could not be opened, inspected or read.
    Unreadable(String),
}

impl ReadFailure {
    fn describe(&self, name: &str) -> String {
        match self {
            ReadFailure::TooLarge => format!("{name} exceeds its declared byte limit"),
            ReadFailure::Unreadable(detail) => format!("cannot read {name}: {detail}"),
        }
    }
}

pub(super) fn load_request(path: &std::path::Path) -> Result<super::protocol::Request, String> {
    let bytes =
        read_bounded(path, MAX_REQUEST_BYTES).map_err(|failure| failure.describe("request"))?;
    let request: super::protocol::Request = serde_json::from_slice(&bytes)
        .map_err(|error| format!("request is not a valid versioned JSON document: {error}"))?;
    validate_request(&request)?;
    Ok(request)
}

/// Read and check the source and graph the request binds, below `directory`.
pub(super) fn admit(
    request: &super::protocol::Request,
    directory: &std::path::Path,
) -> Result<Admitted, String> {
    validate_request(request)?;
    let (source_bytes, graph_bytes) = read_bound_artifacts(request, directory)?;
    check_bound_artifacts(request, &source_bytes, &graph_bytes)?;
    let graph = graph_summary(&graph_bytes)?;
    if graph.inputs != 2 || graph.outputs != 1 || graph.input_nodes != 2 {
        return Err("the selected profile requires two I64 inputs and one I64 output".to_owned());
    }
    Ok(Admitted {
        source_bytes,
        graph_bytes,
    })
}

/// Read the request's source and graph below `directory`, within its limits.
fn read_bound_artifacts(
    request: &super::protocol::Request,
    directory: &std::path::Path,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    let source_path = child_path(directory, &request.program.source_file)?;
    let graph_path = child_path(directory, &request.program.graph_file)?;
    let source_bytes = read_bounded(&source_path, request.limits.maximum_source_bytes)
        .map_err(|failure| failure.describe("program source"))?;
    let graph_bytes = read_bounded(&graph_path, request.limits.maximum_graph_bytes)
        .map_err(|failure| failure.describe("graph"))?;
    Ok((source_bytes, graph_bytes))
}

/// Require the read source and graph bytes to match the request's bindings.
fn check_bound_artifacts(
    request: &super::protocol::Request,
    source_bytes: &[u8],
    graph_bytes: &[u8],
) -> Result<(), String> {
    if hash_bytes(source_bytes) != request.program.source_sha256
        || source_bytes != super::protocol::SCORE_SOURCE.as_bytes()
    {
        return Err("program source differs from the frozen score source".to_owned());
    }
    if hash_bytes(graph_bytes) != request.program.graph_sha256 {
        return Err("graph artifact digest differs from the request binding".to_owned());
    }
    Ok(())
}

pub(super) fn validate_request(request: &super::protocol::Request) -> Result<(), String> {
    if request.format != super::protocol::REQUEST_FORMAT
        || request.version != super::protocol::SCHEMA_VERSION
    {
        return Err("unsupported interaction-net request format or version".to_owned());
    }
    if request.request_id.trim().is_empty() || request.request_id.len() > MAX_REQUEST_ID_BYTES {
        return Err("request id must contain 1 to 128 bytes".to_owned());
    }
    validate_program(&request.program)?;
    validate_backend(&request.backend)?;
    validate_limits(&request.limits)?;
    validate_score_domain(&request.score_domain)
}

fn validate_score_domain(domain: &super::protocol::ScoreDomain) -> Result<(), String> {
    if domain.revision != DOMAIN_REVISION
        || domain.minimum_feature != 0
        || domain.maximum_feature != DOMAIN_MAXIMUM
    {
        return Err("score domain must be score-7x-3y-safe-domain/1 over 0..=1000000".to_owned());
    }
    Ok(())
}

fn validate_program(program: &super::protocol::ProgramBinding) -> Result<(), String> {
    if program.profile != PROGRAM_PROFILE || program.program_revision != PROGRAM_REVISION {
        return Err("program profile or program revision is not admitted".to_owned());
    }
    if program.source_sha256 != hash_bytes(super::protocol::SCORE_SOURCE.as_bytes()) {
        return Err("the request binds a source other than the frozen score".to_owned());
    }
    if !is_sha256(&program.graph_sha256) || !is_hex_digest(&program.graph_id_blake3) {
        return Err("graph identities must be canonical SHA-256 and BLAKE3 digests".to_owned());
    }
    validate_relative(&program.source_file)?;
    validate_relative(&program.graph_file)
}

fn validate_backend(backend: &super::protocol::BackendBinding) -> Result<(), String> {
    if !has_admitted_revisions(backend) {
        return Err(
            "Noble source, net contract, lowering, rule, or representation identity differs"
                .to_owned(),
        );
    }
    if !is_sha256(&backend.binary_sha256) {
        return Err("Noble binary identity must be canonical SHA-256".to_owned());
    }
    validate_toolchain(&backend.toolchain)?;
    validate_artifact_path(&backend.build_artifact_path)
}

fn validate_toolchain(toolchain: &str) -> Result<(), String> {
    if toolchain.trim().is_empty() || toolchain.len() > MAX_TOOLCHAIN_BYTES {
        return Err("toolchain identity must contain 1 to 512 bytes".to_owned());
    }
    Ok(())
}

fn validate_artifact_path(path: &str) -> Result<(), String> {
    if !std::path::Path::new(path).is_absolute() || path.len() > MAX_PATH_BYTES {
        return Err("build artifact path must be absolute and at most 4096 bytes".to_owned());
    }
    Ok(())
}

fn has_admitted_revisions(backend: &super::protocol::BackendBinding) -> bool {
    [
        backend.noble_source_revision.as_str(),
        backend.net_contract_revision.as_str(),
        backend.lowering_revision.as_str(),
        backend.rule_revision.as_str(),
        backend.representation_revision.as_str(),
    ] == [
        super::versions::NOBLE_SOURCE_REVISION,
        super::versions::NET_CONTRACT_REVISION,
        super::versions::LOWERING_REVISION,
        super::versions::RULE_REVISION,
        super::versions::REPRESENTATION_REVISION,
    ]
}

fn validate_limits(limits: &super::protocol::Limits) -> Result<(), String> {
    let is_within = |value: usize, maximum: usize| (1..=maximum).contains(&value);
    if !is_within(limits.maximum_rows, MAX_ROWS)
        || !is_within(limits.maximum_source_bytes, MAX_SOURCE_BYTES)
        || !is_within(limits.maximum_graph_bytes, MAX_STREAM_BYTES)
        || !is_within(limits.maximum_input_bytes, MAX_STREAM_BYTES)
        || !is_within(limits.maximum_output_bytes, MAX_STREAM_BYTES)
        || !is_within(limits.maximum_binary_bytes, MAX_BINARY_BYTES)
    {
        return Err("row and byte limits must be positive and within their maxima".to_owned());
    }
    if !(1..=MAX_TIMEOUT_MILLIS).contains(&limits.timeout_millis)
        || !(1..=MAX_FUEL).contains(&limits.interaction_fuel)
    {
        return Err("process timeout and interaction fuel must be within their maxima".to_owned());
    }
    Ok(())
}

/// The shape of an admitted graph: inputs declared, input nodes and outputs.
#[derive(Default)]
pub(super) struct GraphSummary {
    pub(super) inputs: usize,
    pub(super) input_nodes: usize,
    pub(super) outputs: usize,
}

/// Admit only finite acyclic Input/Const/wrapping Add/Sub/Mul graphs whose
/// nodes are canonical, sequential and refer to prior nodes.
pub(super) fn graph_summary(bytes: &[u8]) -> Result<GraphSummary, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "graph is not UTF-8".to_owned())?;
    let mut lines = text.lines();
    if lines.next() != Some(GRAPH_HEADER) {
        return Err("graph is not the selected ngraph-i64/0 format".to_owned());
    }
    let mut summary = GraphSummary::default();
    let mut nodes = 0_usize;
    let mut input_slots = std::collections::BTreeSet::new();
    let mut has_subject = false;
    for line in lines {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            ["subject", "extracted", _, "closure", _] if !has_subject => has_subject = true,
            ["slot", "input", "i64"] => summary.inputs += 1,
            ["out", output] => {
                if parse_node(output)? >= nodes {
                    return Err("graph output refers to a non-prior node".to_owned());
                }
                summary.outputs += 1;
            }
            [node, "=", "input", slot] => {
                require_node_index(node, nodes)?;
                let slot = slot
                    .parse::<usize>()
                    .map_err(|_| "input slot is not a bounded unsigned index".to_owned())?;
                if slot > 1 || !input_slots.insert(slot) {
                    return Err("graph input slot is duplicated or unsupported".to_owned());
                }
                summary.input_nodes += 1;
                nodes += 1;
            }
            [node, "=", "const", "i64", value] => {
                require_node_index(node, nodes)?;
                value
                    .parse::<i64>()
                    .map_err(|_| "graph I64 constant is malformed".to_owned())?;
                nodes += 1;
            }
            [node, "=", operation, left, right]
                if ["i64.add", "i64.sub", "i64.mul"].contains(operation) =>
            {
                require_node_index(node, nodes)?;
                if parse_node(left)? >= nodes || parse_node(right)? >= nodes {
                    return Err("graph operation refers to a non-prior node".to_owned());
                }
                nodes += 1;
            }
            _ => return Err("graph contains an unsupported node, slot, shape or output".to_owned()),
        }
    }
    if !has_subject || input_slots.len() != 2 {
        return Err("graph lacks its extracted identity or complete input slots".to_owned());
    }
    Ok(summary)
}

fn require_node_index(text: &str, expected: usize) -> Result<(), String> {
    if parse_node(text)? != expected {
        return Err("graph node indices are not canonical and sequential".to_owned());
    }
    Ok(())
}

fn parse_node(text: &str) -> Result<usize, String> {
    text.strip_prefix('%')
        .ok_or_else(|| "graph node reference lacks %".to_owned())?
        .parse::<usize>()
        .map_err(|_| "graph node reference is malformed".to_owned())
}

fn child_path(directory: &std::path::Path, relative: &str) -> Result<std::path::PathBuf, String> {
    validate_relative(relative)?;
    let root = directory
        .canonicalize()
        .map_err(|error| format!("cannot resolve request directory: {error}"))?;
    let canonical = root
        .join(relative)
        .canonicalize()
        .map_err(|error| format!("cannot resolve request asset {relative:?}: {error}"))?;
    if !canonical.starts_with(&root) || !canonical.is_file() {
        return Err("request asset must be a regular file below the request directory".to_owned());
    }
    Ok(canonical)
}

fn validate_relative(text: &str) -> Result<(), String> {
    let path = std::path::Path::new(text);
    if text.is_empty()
        || path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Err("request asset path must be a relative normal path".to_owned());
    }
    Ok(())
}

/// Read at most `maximum` bytes of `path`, refusing a larger file.
pub(super) fn read_bounded(path: &std::path::Path, maximum: usize) -> Result<Vec<u8>, ReadFailure> {
    let unreadable = |error: std::io::Error| ReadFailure::Unreadable(error.to_string());
    let limit = u64::try_from(maximum)
        .map_err(|_| ReadFailure::Unreadable("byte limit exceeds u64".to_owned()))?;
    let file = std::fs::File::open(path).map_err(unreadable)?;
    if file.metadata().map_err(unreadable)?.len() > limit {
        return Err(ReadFailure::TooLarge);
    }
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(file, limit.saturating_add(1)),
        &mut bytes,
    )
    .map_err(unreadable)?;
    if bytes.len() > maximum {
        return Err(ReadFailure::TooLarge);
    }
    Ok(bytes)
}

pub(super) fn hash_bytes(bytes: &[u8]) -> String {
    format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes(bytes).to_hex()
    )
}

fn is_sha256(text: &str) -> bool {
    text.strip_prefix("sha256:").is_some_and(is_hex_digest)
}

fn is_hex_digest(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

const MAX_REQUEST_BYTES: usize = 16 * 1024 * 1024;
const MAX_FUEL: u64 = 2_097_152;

pub(crate) struct Admitted {
    pub(crate) source_bytes: Vec<u8>,
    pub(crate) graph_bytes: Vec<u8>,
}

pub(crate) fn load_request(path: &std::path::Path) -> Result<super::Request, String> {
    let bytes = read_bounded(path, MAX_REQUEST_BYTES, "request")?;
    let request: super::Request = serde_json::from_slice(&bytes)
        .map_err(|error| format!("request is not a valid versioned JSON document: {error}"))?;
    validate_request(&request)?;
    Ok(request)
}

pub(crate) fn admit(
    request: &super::Request,
    directory: &std::path::Path,
) -> Result<Admitted, String> {
    validate_request(request)?;
    let source_path = child_path(directory, &request.program.source_file)?;
    let graph_path = child_path(directory, &request.program.graph_file)?;
    let source_bytes = read_bounded(
        &source_path,
        request.limits.maximum_source_bytes,
        "program source",
    )?;
    let graph_bytes = read_bounded(&graph_path, request.limits.maximum_graph_bytes, "graph")?;
    let source_sha256 = hash_bytes(&source_bytes);
    let graph_sha256 = hash_bytes(&graph_bytes);
    if source_sha256 != request.program.source_sha256 {
        return Err("program source digest differs from the request binding".to_owned());
    }
    if source_bytes != super::SCORE_SOURCE.as_bytes() {
        return Err("the selected score profile does not admit this source program".to_owned());
    }
    if graph_sha256 != request.program.graph_sha256 {
        return Err("graph artifact digest differs from the request binding".to_owned());
    }
    let graph = graph_summary(&graph_bytes)?;
    if graph.inputs != 2 || graph.outputs != 1 || graph.input_nodes != 2 {
        return Err("the selected profile requires two I64 inputs and one I64 output".to_owned());
    }
    Ok(Admitted {
        source_bytes,
        graph_bytes,
    })
}

pub(crate) fn validate_request(request: &super::Request) -> Result<(), String> {
    if request.format != super::REQUEST_FORMAT || request.version != super::SCHEMA_VERSION {
        return Err("unsupported interaction-net request format or version".to_owned());
    }
    if request.request_id.trim().is_empty() || request.request_id.len() > 128 {
        return Err("request id must contain 1 to 128 bytes".to_owned());
    }
    validate_program(&request.program)?;
    validate_snapshot(&request.snapshot)?;
    validate_backend(&request.backend)?;
    validate_limits(&request.limits)?;
    validate_ranking(&request.ranking)?;
    if request.snapshot.ranking_policy_revision != request.ranking.revision {
        return Err("snapshot and request ranking policy revisions differ".to_owned());
    }
    if request.retrieval_coverage.trim().is_empty() || request.retrieval_coverage.len() > 256 {
        return Err("retrieval coverage must contain 1 to 256 bytes".to_owned());
    }
    validate_candidates(request)?;
    Ok(())
}

fn validate_program(program: &super::ProgramBinding) -> Result<(), String> {
    if program.profile != "inet-score-7x3-i64/1" || program.program_revision != "mneme-score-7x3/1"
    {
        return Err("program profile or program revision is not admitted".to_owned());
    }
    if !is_sha256(&program.source_sha256) || !is_sha256(&program.graph_sha256) {
        return Err("source and graph identities must be canonical SHA-256".to_owned());
    }
    if !is_hex_digest(&program.graph_id_blake3) {
        return Err("Noble graph identity must be 64 lowercase hexadecimal digits".to_owned());
    }
    validate_relative(&program.source_file)?;
    validate_relative(&program.graph_file)
}

fn validate_snapshot(snapshot: &super::SnapshotBinding) -> Result<(), String> {
    for (name, value) in [
        ("snapshot id", snapshot.snapshot_id.as_str()),
        ("snapshot revision", snapshot.revision.as_str()),
        ("scope", snapshot.scope.as_str()),
        ("principal", snapshot.principal.as_str()),
        ("projection revision", snapshot.projection_revision.as_str()),
        (
            "feature policy revision",
            snapshot.feature_policy_revision.as_str(),
        ),
        (
            "ranking policy revision",
            snapshot.ranking_policy_revision.as_str(),
        ),
    ] {
        if value.trim().is_empty() || value.len() > 256 {
            return Err(format!("{name} must contain 1 to 256 bytes"));
        }
    }
    Ok(())
}

fn validate_backend(backend: &super::BackendBinding) -> Result<(), String> {
    if backend.noble_source_revision != super::NOBLE_SOURCE_REVISION
        || backend.net_contract_revision != super::NET_CONTRACT_REVISION
        || backend.lowering_revision != super::LOWERING_REVISION
        || backend.rule_revision != super::RULE_REVISION
        || backend.representation_revision != super::REPRESENTATION_REVISION
    {
        return Err(
            "Noble source, net contract, lowering, rule, or representation identity differs"
                .to_owned(),
        );
    }
    if !is_sha256(&backend.binary_sha256) {
        return Err("Noble binary identity must be canonical SHA-256".to_owned());
    }
    if backend.toolchain.trim().is_empty() || backend.toolchain.len() > 512 {
        return Err("toolchain identity must contain 1 to 512 bytes".to_owned());
    }
    if backend.build_artifact_path.trim().is_empty() || backend.build_artifact_path.len() > 4096 {
        return Err("build artifact path must contain 1 to 4096 bytes".to_owned());
    }
    Ok(())
}

fn validate_limits(limits: &super::Limits) -> Result<(), String> {
    if limits.maximum_rows == 0 || limits.maximum_rows > 8192 {
        return Err("maximum rows must be in 1..=8192".to_owned());
    }
    if limits.maximum_source_bytes == 0 || limits.maximum_source_bytes > 1_048_576 {
        return Err("source-byte limit must be in 1..=1048576".to_owned());
    }
    if limits.maximum_graph_bytes == 0 || limits.maximum_graph_bytes > 16_777_216 {
        return Err("graph-byte limit must be in 1..=16777216".to_owned());
    }
    if limits.maximum_input_bytes == 0 || limits.maximum_input_bytes > 16_777_216 {
        return Err("input-byte limit must be in 1..=16777216".to_owned());
    }
    if limits.maximum_output_bytes == 0 || limits.maximum_output_bytes > 16_777_216 {
        return Err("output-byte limit must be in 1..=16777216".to_owned());
    }
    if limits.timeout_millis == 0 || limits.timeout_millis > 60_000 {
        return Err("process timeout must be in 1..=60000 milliseconds".to_owned());
    }
    if limits.interaction_fuel == 0 || limits.interaction_fuel > MAX_FUEL {
        return Err("interaction fuel must be in 1..=2097152".to_owned());
    }
    if limits.maximum_binary_bytes == 0 || limits.maximum_binary_bytes > 536_870_912 {
        return Err("binary-byte limit must be in 1..=536870912".to_owned());
    }
    Ok(())
}

fn validate_ranking(policy: &super::RankingPolicy) -> Result<(), String> {
    if policy.revision != "score-7x-3y-safe-domain/1"
        || policy.minimum_feature != 0
        || policy.maximum_feature != 1_000_000
        || policy.tie_break != "candidate-id-ascending"
    {
        return Err("ranking profile must be score-7x-3y-safe-domain/1".to_owned());
    }
    Ok(())
}

fn validate_candidates(request: &super::Request) -> Result<(), String> {
    if request.candidates.is_empty() || request.candidates.len() > request.limits.maximum_rows {
        return Err("candidate row count is empty or exceeds its declared limit".to_owned());
    }
    if request.top_k == 0 || request.top_k > request.candidates.len() {
        return Err("top-k must be in 1..=candidate count".to_owned());
    }
    let mut ids = std::collections::BTreeSet::new();
    for (index, candidate) in request.candidates.iter().enumerate() {
        if candidate.candidate_id.trim().is_empty()
            || candidate.candidate_id.len() > 256
            || !ids.insert(candidate.candidate_id.as_str())
        {
            return Err("candidate ids must be nonempty, bounded and unique".to_owned());
        }
        if candidate.input_index != index || candidate.output_index != 0 {
            return Err("candidate input/output mapping must be complete and ordered".to_owned());
        }
        if candidate.snapshot_revision != request.snapshot.revision
            || candidate.scope != request.snapshot.scope
        {
            return Err("candidate row is not from the request's one scoped snapshot".to_owned());
        }
        if candidate.source_revision_ids.is_empty()
            || candidate
                .source_revision_ids
                .iter()
                .any(|id| id.trim().is_empty())
            || has_duplicates(&candidate.source_revision_ids)
        {
            return Err("candidate source revision mapping is empty or duplicated".to_owned());
        }
        if candidate.support_ids.is_empty()
            || candidate.support_ids.iter().any(|id| id.trim().is_empty())
            || has_duplicates(&candidate.support_ids)
        {
            return Err("candidate support mapping is empty or duplicated".to_owned());
        }
        ranking_score(candidate.x, candidate.y, &request.ranking)?;
    }
    Ok(())
}

pub(crate) fn ranking_score(x: i64, y: i64, policy: &super::RankingPolicy) -> Result<i64, String> {
    if x < policy.minimum_feature
        || y < policy.minimum_feature
        || x > policy.maximum_feature
        || y > policy.maximum_feature
    {
        return Err("ranking feature is outside 0..=1000000; values are never clamped".to_owned());
    }
    let left = x
        .checked_mul(7)
        .ok_or_else(|| "ranking intermediate 7*x overflows".to_owned())?;
    let right = y
        .checked_mul(3)
        .ok_or_else(|| "ranking intermediate 3*y overflows".to_owned())?;
    left.checked_add(right)
        .ok_or_else(|| "ranking sum overflows".to_owned())
}

pub(super) fn graph_summary(bytes: &[u8]) -> Result<GraphSummary, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "graph is not UTF-8".to_owned())?;
    let mut lines = text.lines();
    if lines.next() != Some("ngraph-ir/0 ngraph-i64/0") {
        return Err("graph is not the selected ngraph-i64/0 format".to_owned());
    }
    let mut summary = GraphSummary::default();
    let mut nodes = 0usize;
    let mut input_slots = std::collections::BTreeSet::new();
    let mut saw_subject = false;
    for line in lines {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            ["subject", "extracted", _, "closure", _] if !saw_subject => {
                saw_subject = true;
            }
            ["slot", "input", "i64"] => summary.inputs += 1,
            ["out", output] => {
                if parse_node(output)? >= nodes {
                    return Err("graph output refers to a non-prior node".to_owned());
                }
                summary.outputs += 1;
            }
            [node, "=", "input", slot] => {
                check_node_index(node, nodes)?;
                let slot = slot
                    .parse::<usize>()
                    .map_err(|_| "input slot is not a bounded unsigned index".to_owned())?;
                if !input_slots.insert(slot) || slot > 1 {
                    return Err("graph input slot is duplicated or unsupported".to_owned());
                }
                summary.input_nodes += 1;
                nodes += 1;
            }
            [node, "=", "const", "i64", value] => {
                check_node_index(node, nodes)?;
                value
                    .parse::<i64>()
                    .map_err(|_| "graph I64 constant is malformed".to_owned())?;
                nodes += 1;
            }
            [node, "=", operation, left, right]
                if ["i64.add", "i64.sub", "i64.mul"].contains(operation) =>
            {
                check_node_index(node, nodes)?;
                if parse_node(left)? >= nodes || parse_node(right)? >= nodes {
                    return Err("graph operation refers to a non-prior node".to_owned());
                }
                nodes += 1;
            }
            _ => return Err("graph contains an unsupported node, slot, shape or output".to_owned()),
        }
    }
    if !saw_subject || input_slots != [0, 1].into_iter().collect() {
        return Err("graph lacks its extracted identity or complete input slots".to_owned());
    }
    Ok(summary)
}

#[derive(Default)]
pub(super) struct GraphSummary {
    pub(super) inputs: usize,
    pub(super) input_nodes: usize,
    pub(super) outputs: usize,
}

fn check_node_index(text: &str, expected: usize) -> Result<(), String> {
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
    let path = root.join(relative);
    let canonical = path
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

fn read_bounded(path: &std::path::Path, maximum: usize, name: &str) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path)
        .map_err(|error| format!("cannot open {name} {}: {error}", path.display()))?;
    let size = file
        .metadata()
        .map_err(|error| format!("cannot inspect {name}: {error}"))?
        .len();
    if size > u64::try_from(maximum).unwrap_or(u64::MAX) {
        return Err(format!("{name} exceeds its declared byte limit"));
    }
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(maximum));
    let mut limited = std::io::Read::take(
        file,
        u64::try_from(maximum.saturating_add(1)).unwrap_or(u64::MAX),
    );
    std::io::Read::read_to_end(&mut limited, &mut bytes)
        .map_err(|error| format!("cannot read {name}: {error}"))?;
    if bytes.len() > maximum {
        return Err(format!("{name} exceeds its declared byte limit"));
    }
    Ok(bytes)
}

pub(crate) fn hash_bytes(bytes: &[u8]) -> String {
    format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes(bytes).to_hex()
    )
}

pub(crate) fn file_digest(path: &std::path::Path, maximum: usize) -> Result<String, String> {
    read_bounded(path, maximum, "Noble executable").map(|bytes| hash_bytes(&bytes))
}

pub(crate) fn read_generated_graph(
    path: &std::path::Path,
    maximum: usize,
) -> Result<Vec<u8>, String> {
    read_bounded(path, maximum, "Noble-generated graph")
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

fn has_duplicates(values: &[String]) -> bool {
    values
        .iter()
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        != values.len()
}

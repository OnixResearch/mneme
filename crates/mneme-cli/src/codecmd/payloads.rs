//! Canonical Preserves payload builders and envelope property helpers for indexed code.

use super::{git, oracle, treesitter};

pub(super) fn symbol_record_id(
    repo_name: &str,
    parsed: &treesitter::ParsedFile,
    sym: &treesitter::ParsedSymbol,
) -> mneme_core::RecordId {
    oracle::det_record_id(&format!(
        "code:sym:{repo_name}:{}:{}:{}",
        parsed.path,
        sym.kind.as_str(),
        sym.qualified_name
    ))
}

pub(super) fn build_repo_payload(
    repo_name: &str,
    repo_root: &std::path::Path,
    git_rev: git::Rev<'_>,
    file_count: usize,
) -> mneme_core::Payload {
    let props = repo_properties(repo_name, repo_root, git_rev, file_count);
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol("repo"),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(repo_name.to_owned()),
        ),
        (mneme_core::Symbol::from("properties"), props),
    ])
}

fn repo_properties(
    repo_name: &str,
    repo_root: &std::path::Path,
    git_rev: git::Rev<'_>,
    file_count: usize,
) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("external-id"),
            mneme_core::Value::string(format!("code:repo:{repo_name}")),
        ),
        (
            mneme_core::Symbol::from("git-rev"),
            mneme_core::Value::string(git_rev.0.to_owned()),
        ),
        (
            mneme_core::Symbol::from("indexed-files"),
            mneme_core::Value::string(file_count.to_string()),
        ),
        (
            mneme_core::Symbol::from("repo"),
            mneme_core::Value::string(repo_name.to_owned()),
        ),
        (
            mneme_core::Symbol::from("repo-root"),
            mneme_core::Value::string(repo_root.display().to_string()),
        ),
    ])
}

pub(super) fn build_file_payload(
    repo_name: &str,
    parsed: &treesitter::ParsedFile,
    git_rev: git::Rev<'_>,
    src_pin: mneme_core::SourcePin,
    digest: mneme_core::ContentDigest,
) -> mneme_core::Payload {
    let path = parsed.path.as_str();
    let props = file_properties(repo_name, parsed, git_rev, src_pin, digest);
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol("file"),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(path.to_owned()),
        ),
        (mneme_core::Symbol::from("properties"), props),
    ])
}

fn file_properties(
    repo_name: &str,
    parsed: &treesitter::ParsedFile,
    git_rev: git::Rev<'_>,
    src_pin: mneme_core::SourcePin,
    digest: mneme_core::ContentDigest,
) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary(
        file_identity_properties(repo_name, parsed, git_rev, digest)
            .into_iter()
            .chain(file_source_properties(src_pin)),
    )
}

fn file_identity_properties(
    repo_name: &str,
    parsed: &treesitter::ParsedFile,
    git_rev: git::Rev<'_>,
    digest: mneme_core::ContentDigest,
) -> [(mneme_core::Symbol, mneme_core::Value); 6] {
    [
        (
            mneme_core::Symbol::from("content-digest"),
            mneme_core::Value::string(digest.to_hex()),
        ),
        (
            mneme_core::Symbol::from("external-id"),
            mneme_core::Value::string(format!("code:file:{repo_name}:{}", parsed.path.as_str())),
        ),
        (
            mneme_core::Symbol::from("git-rev"),
            mneme_core::Value::string(git_rev.0.to_owned()),
        ),
        (
            mneme_core::Symbol::from("language"),
            mneme_core::Value::string(parsed.language.as_str().to_owned()),
        ),
        (
            mneme_core::Symbol::from("path"),
            mneme_core::Value::string(parsed.path.as_str().to_owned()),
        ),
        (
            mneme_core::Symbol::from("repo"),
            mneme_core::Value::string(repo_name.to_owned()),
        ),
    ]
}

fn file_source_properties(
    src_pin: mneme_core::SourcePin,
) -> [(mneme_core::Symbol, mneme_core::Value); 1] {
    [(mneme_core::Symbol::from("source"), src_pin.to_value())]
}

struct SymbolBounds {
    span: mneme_core::SourceSpan,
    end_byte: i64,
    start_byte: i64,
    start_line: i64,
    end_line: i64,
}

struct SymbolLocation<'a> {
    path: git::RepoPath<'a>,
    git_rev: git::Rev<'a>,
}

pub(super) fn build_symbol_payload(
    repo_name: &str,
    path: git::RepoPath<'_>,
    git_rev: git::Rev<'_>,
    src_pin: mneme_core::SourcePin,
    sym: &treesitter::ParsedSymbol,
) -> Result<mneme_core::Payload, crate::CliError> {
    let props = symbol_payload_properties(repo_name, path, git_rev, src_pin, sym)?;
    Ok(mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol(sym.kind.as_str()),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(sym.qualified_name.clone()),
        ),
        (mneme_core::Symbol::from("properties"), props),
    ]))
}

fn symbol_payload_properties(
    repo_name: &str,
    path: git::RepoPath<'_>,
    git_rev: git::Rev<'_>,
    src_pin: mneme_core::SourcePin,
    sym: &treesitter::ParsedSymbol,
) -> Result<mneme_core::Value, crate::CliError> {
    let bounds = symbol_bounds(sym)?;
    Ok(symbol_properties(
        repo_name,
        SymbolLocation { path, git_rev },
        src_pin,
        sym,
        &bounds,
    ))
}

fn symbol_bounds(sym: &treesitter::ParsedSymbol) -> Result<SymbolBounds, crate::CliError> {
    Ok(SymbolBounds {
        span: mneme_core::SourceSpan::new(sym.start_byte, sym.end_byte_inclusive)
            .map_err(|msg| crate::CliError::Message(msg.to_owned()))?,
        end_byte: try_symbol_i64(sym.end_byte_inclusive, "byte offset")?,
        start_byte: try_symbol_i64(sym.start_byte, "byte offset")?,
        start_line: try_symbol_i64(sym.start_line, "line")?,
        end_line: try_symbol_i64(sym.end_line, "line")?,
    })
}

fn symbol_external_id(
    repo_name: &str,
    path: git::RepoPath<'_>,
    sym: &treesitter::ParsedSymbol,
) -> String {
    format!(
        "code:sym:{repo_name}:{}:{}:{}",
        path.0,
        sym.kind.as_str(),
        sym.qualified_name
    )
}

fn symbol_properties(
    repo_name: &str,
    location: SymbolLocation<'_>,
    src_pin: mneme_core::SourcePin,
    sym: &treesitter::ParsedSymbol,
    bounds: &SymbolBounds,
) -> mneme_core::Value {
    let identity = symbol_identity_properties(repo_name, location, sym, bounds);
    mneme_core::Value::symbol_dictionary(
        identity
            .into_iter()
            .chain(symbol_value_properties(repo_name, src_pin, sym, bounds)),
    )
}

fn symbol_identity_properties(
    repo_name: &str,
    location: SymbolLocation<'_>,
    sym: &treesitter::ParsedSymbol,
    bounds: &SymbolBounds,
) -> [(mneme_core::Symbol, mneme_core::Value); 7] {
    [
        (
            mneme_core::Symbol::from("end-byte"),
            mneme_core::Value::integer(bounds.end_byte),
        ),
        (
            mneme_core::Symbol::from("end-line"),
            mneme_core::Value::integer(bounds.end_line),
        ),
        (
            mneme_core::Symbol::from("external-id"),
            mneme_core::Value::string(symbol_external_id(repo_name, location.path, sym)),
        ),
        (
            mneme_core::Symbol::from("file"),
            mneme_core::Value::string(location.path.0.to_owned()),
        ),
        (
            mneme_core::Symbol::from("git-rev"),
            mneme_core::Value::string(location.git_rev.0.to_owned()),
        ),
        (
            mneme_core::Symbol::from("name"),
            mneme_core::Value::string(sym.name.clone()),
        ),
        (
            mneme_core::Symbol::from("qualified-name"),
            mneme_core::Value::string(sym.qualified_name.clone()),
        ),
    ]
}

fn symbol_value_properties(
    repo_name: &str,
    src_pin: mneme_core::SourcePin,
    sym: &treesitter::ParsedSymbol,
    bounds: &SymbolBounds,
) -> [(mneme_core::Symbol, mneme_core::Value); 6] {
    [
        (
            mneme_core::Symbol::from("repo"),
            mneme_core::Value::string(repo_name.to_owned()),
        ),
        (mneme_core::Symbol::from("source"), src_pin.to_value()),
        (mneme_core::Symbol::from("span"), bounds.span.to_value()),
        (
            mneme_core::Symbol::from("start-byte"),
            mneme_core::Value::integer(bounds.start_byte),
        ),
        (
            mneme_core::Symbol::from("start-line"),
            mneme_core::Value::integer(bounds.start_line),
        ),
        (
            mneme_core::Symbol::from("visibility"),
            mneme_core::Value::symbol(sym.visibility.as_str()),
        ),
    ]
}

fn try_symbol_i64(value: u64, field: &str) -> Result<i64, crate::CliError> {
    i64::try_from(value)
        .map_err(|_| crate::CliError::Message(format!("symbol {field} exceeds i64")))
}

pub(super) struct RelationOrigin<'a> {
    pub(super) repo_name: &'a str,
    pub(super) origin_file: &'a str,
}

pub(super) fn insert_code_relation(
    out: &mut std::collections::BTreeMap<mneme_core::RecordId, mneme_core::Payload>,
    rel_type: &str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    origin: RelationOrigin<'_>,
) {
    let rel_id = oracle::det_record_id(&format!("code:rel:{rel_type}:{from}:{to}"));
    out.insert(rel_id, relation_payload(rel_type, from, to, origin));
}

fn relation_payload(
    rel_type: &str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    origin: RelationOrigin<'_>,
) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            mneme_core::Value::symbol(rel_type),
        ),
        (
            mneme_core::Symbol::from("from"),
            oracle::local_entity_ref(from),
        ),
        (mneme_core::Symbol::from("to"), oracle::local_entity_ref(to)),
        (
            mneme_core::Symbol::from("properties"),
            relation_properties(&origin),
        ),
    ])
}

fn relation_properties(origin: &RelationOrigin<'_>) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("origin-file"),
            mneme_core::Value::string(origin.origin_file.to_owned()),
        ),
        (
            mneme_core::Symbol::from("repo"),
            mneme_core::Value::string(origin.repo_name.to_owned()),
        ),
    ])
}

pub(super) fn indexed_symbol_from_envelope(
    path: &str,
    env: &mneme_core::RecordEnvelope,
) -> Option<treesitter::IndexedSymbolRef> {
    let kind_str = env
        .payload
        .get("entity-type")
        .and_then(mneme_core::Value::as_symbol)?;
    let kind = indexed_symbol_kind(kind_str.as_str())?;
    let name = prop_string(env, "name")?.to_owned();
    let qualified_name = prop_string(env, "qualified-name")?.to_owned();
    Some(treesitter::IndexedSymbolRef {
        record_id: env.record_id,
        file_path: path.to_owned(),
        kind,
        name,
        qualified_name,
    })
}

fn indexed_symbol_kind(kind_str: &str) -> Option<treesitter::SymbolKind> {
    match kind_str {
        "module" => Some(treesitter::SymbolKind::Module),
        "fn" => Some(treesitter::SymbolKind::Fn),
        "struct" => Some(treesitter::SymbolKind::Struct),
        "trait" => Some(treesitter::SymbolKind::Trait),
        "enum" => Some(treesitter::SymbolKind::Enum),
        "type" => Some(treesitter::SymbolKind::Type),
        "test" => Some(treesitter::SymbolKind::Test),
        _ => None,
    }
}

pub(super) fn prop_string<'a>(env: &'a mneme_core::RecordEnvelope, key: &str) -> Option<&'a str> {
    env.payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .and_then(|props| props.get(&mneme_core::Value::symbol(key)))
        .and_then(mneme_core::Value::as_string)
}

pub(super) fn retained_source_of(
    env: &mneme_core::RecordEnvelope,
) -> Option<(mneme_core::ContentDigest, mneme_core::Symbol)> {
    let content = env.payload.get("content").and_then(|val| {
        mneme_core::SourceContent::from_value(val, &mneme_core::Path::root()).ok()
    })?;
    match content {
        mneme_core::SourceContent::Retained(retained) => {
            Some((retained.digest(), retained.media_type().clone()))
        }
        mneme_core::SourceContent::Unavailable { .. } => None,
    }
}

pub(super) fn retained_digest_of(
    env: &mneme_core::RecordEnvelope,
) -> Option<mneme_core::ContentDigest> {
    retained_source_of(env).map(|(digest, _)| digest)
}

pub(super) fn extract_ref_target(
    env: &mneme_core::RecordEnvelope,
    field: &str,
) -> Option<mneme_core::RecordId> {
    let val = env.payload.get(field)?;
    let reference = mneme_core::Reference::from_value(val, &mneme_core::Path::root()).ok()?;
    reference.target()
}

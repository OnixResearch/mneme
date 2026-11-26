//! Read-only adapters for `vein` clone JSON, `cargo test --message-format=json`,
//! `cargo-octet` JSON, and `just proofs` JSON receipts.
//!
//! Mined clones stay strictly `proposed` (`ast_clone_of` + `Proposal`), and
//! tool outputs are recorded as `oracle_verdict` `Episode` + `Entity` +
//! `Relation` observations without silently promoting any epistemic assertion.

use std::collections::{BTreeMap, BTreeSet};

use sha2::Digest as _;

/// Input format selector for `mneme code ingest-oracle`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum OracleFormat {
    Auto,
    Vein,
    CargoTest,
    CargoOctet,
    JustProofs,
}

/// One `vein` unit reference from `vein --json`.
#[derive(Clone, Debug, serde::Deserialize)]
pub(crate) struct VeinCodeUnitRef {
    pub(crate) repo: String,
    pub(crate) path: String,
    #[serde(default)]
    pub(crate) symbol: String,
    #[serde(default)]
    pub(crate) start_line: u64,
    #[serde(default)]
    pub(crate) end_line: u64,
    #[serde(default)]
    pub(crate) token_count: u64,
    #[serde(default)]
    pub(crate) blake3: String,
}

/// One structural clone match from `vein --json`.
#[derive(Clone, Debug, serde::Deserialize)]
pub(crate) struct VeinCloneMatch {
    pub(crate) jaccard: f64,
    pub(crate) containment: f64,
    #[serde(default)]
    pub(crate) shared_shingles: u64,
    #[serde(default)]
    pub(crate) exact_ast_match: String,
    pub(crate) left: VeinCodeUnitRef,
    pub(crate) right: VeinCodeUnitRef,
}

/// Top-level `vein --json` report.
#[derive(Clone, Debug, serde::Deserialize)]
pub(crate) struct VeinReport {
    #[serde(default)]
    pub(crate) matches: Vec<VeinCloneMatch>,
}

/// One `oracle_verdict` extracted from tool JSON before workspace draft building.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParsedVerdict {
    pub(crate) tool: String,
    pub(crate) verdict: String,
    pub(crate) summary: String,
    pub(crate) file: Option<String>,
    pub(crate) line: Option<u64>,
    pub(crate) column: Option<u64>,
    pub(crate) byte_start: Option<u64>,
    pub(crate) byte_end_exclusive: Option<u64>,
    pub(crate) code: Option<String>,
}

/// Detect the oracle format of `text` when `OracleFormat::Auto` is requested.
pub(crate) fn detect_format(text: &str) -> Result<OracleFormat, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("oracle input is empty".to_owned());
    }
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) {
        if value.get("matches").is_some() && value.get("files_indexed").is_some() {
            return Ok(OracleFormat::Vein);
        }
        if value.get("findings").is_some()
            && value
                .get("metadata")
                .and_then(|m| m.get("tool_name"))
                .and_then(serde_json::Value::as_str)
                == Some("cargo-octet")
        {
            return Ok(OracleFormat::CargoOctet);
        }
        if value.get("findings").is_some() {
            return Ok(OracleFormat::CargoOctet);
        }
        if let Some(tool) = value.get("tool").and_then(serde_json::Value::as_str)
            && (tool.contains("proofs") || tool.contains("kernel"))
        {
            return Ok(OracleFormat::JustProofs);
        }
        if value.get("theorems").is_some() || value.get("axioms_ok").is_some() {
            return Ok(OracleFormat::JustProofs);
        }
        if value.get("reason").is_some() || value.get("type").is_some() {
            return Ok(OracleFormat::CargoTest);
        }
    }
    for line in trimmed.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(line)
            && (value.get("reason").is_some() || value.get("type").is_some())
        {
            return Ok(OracleFormat::CargoTest);
        }
    }
    Err("could not auto-detect oracle JSON format".to_owned())
}

/// Parse `vein --json` clone output.
pub(crate) fn parse_vein_report(text: &str) -> Result<VeinReport, String> {
    serde_json::from_str::<VeinReport>(text)
        .map_err(|error| format!("invalid vein clone JSON: {error}"))
}

/// Parse `cargo test --message-format=json` (NDJSON) or libtest JSON lines.
pub(crate) fn parse_cargo_test(text: &str) -> Result<Vec<ParsedVerdict>, String> {
    let mut verdicts = Vec::new();
    for (idx, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let value: serde_json::Value = serde_json::from_str(line)
            .map_err(|error| format!("invalid cargo test JSON on line {}: {error}", idx + 1))?;
        if let Some(reason) = value.get("reason").and_then(serde_json::Value::as_str) {
            match reason {
                "compiler-message" => {
                    if let Some(msg) = value.get("message") {
                        let level = msg
                            .get("level")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("note");
                        let text_msg = msg
                            .get("message")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("");
                        let code = msg
                            .get("code")
                            .and_then(|c| c.get("code"))
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned);
                        let primary = msg
                            .get("spans")
                            .and_then(serde_json::Value::as_array)
                            .and_then(|spans| {
                                spans
                                    .iter()
                                    .find(|s| {
                                        s.get("is_primary").and_then(serde_json::Value::as_bool)
                                            == Some(true)
                                    })
                                    .or_else(|| spans.first())
                            });
                        let file = primary
                            .and_then(|s| s.get("file_name"))
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned);
                        let line_num = primary
                            .and_then(|s| s.get("line_start"))
                            .and_then(serde_json::Value::as_u64);
                        let col_num = primary
                            .and_then(|s| s.get("column_start"))
                            .and_then(serde_json::Value::as_u64);
                        let byte_start = primary
                            .and_then(|s| s.get("byte_start"))
                            .and_then(serde_json::Value::as_u64);
                        let byte_end = primary
                            .and_then(|s| s.get("byte_end"))
                            .and_then(serde_json::Value::as_u64);
                        let verdict = if level == "error" { "failed" } else { level };
                        verdicts.push(ParsedVerdict {
                            tool: "cargo-test".to_owned(),
                            verdict: verdict.to_owned(),
                            summary: text_msg.to_owned(),
                            file,
                            line: line_num,
                            column: col_num,
                            byte_start,
                            byte_end_exclusive: byte_end,
                            code,
                        });
                    }
                }
                "build-finished" => {
                    let success = value
                        .get("success")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false);
                    verdicts.push(ParsedVerdict {
                        tool: "cargo-test".to_owned(),
                        verdict: if success {
                            "passed".to_owned()
                        } else {
                            "failed".to_owned()
                        },
                        summary: if success {
                            "cargo build-finished: success".to_owned()
                        } else {
                            "cargo build-finished: failed".to_owned()
                        },
                        file: None,
                        line: None,
                        column: None,
                        byte_start: None,
                        byte_end_exclusive: None,
                        code: None,
                    });
                }
                _ => {}
            }
        } else if let Some(kind) = value.get("type").and_then(serde_json::Value::as_str) {
            let event = value
                .get("event")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if kind == "test" && matches!(event, "ok" | "failed" | "ignored") {
                let name = value
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("unknown");
                let verdict = match event {
                    "ok" => "passed",
                    "failed" => "failed",
                    _ => "skipped",
                };
                verdicts.push(ParsedVerdict {
                    tool: "cargo-test".to_owned(),
                    verdict: verdict.to_owned(),
                    summary: format!("test {name}: {event}"),
                    file: None,
                    line: None,
                    column: None,
                    byte_start: None,
                    byte_end_exclusive: None,
                    code: Some(name.to_owned()),
                });
            } else if kind == "suite" && matches!(event, "ok" | "failed") {
                let passed = value
                    .get("passed")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0);
                let failed = value
                    .get("failed")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0);
                verdicts.push(ParsedVerdict {
                    tool: "cargo-test".to_owned(),
                    verdict: if event == "ok" {
                        "passed".to_owned()
                    } else {
                        "failed".to_owned()
                    },
                    summary: format!("test suite {event}: passed={passed}, failed={failed}"),
                    file: None,
                    line: None,
                    column: None,
                    byte_start: None,
                    byte_end_exclusive: None,
                    code: None,
                });
            }
        }
    }
    if verdicts.is_empty() {
        return Err("cargo test JSON contained no recognized verdict entries".to_owned());
    }
    Ok(verdicts)
}

/// Parse `cargo-octet` JSON (`baseline` / `check --output-format json`).
pub(crate) fn parse_cargo_octet(text: &str) -> Result<Vec<ParsedVerdict>, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| format!("invalid cargo-octet JSON: {error}"))?;
    let findings = value
        .get("findings")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "cargo-octet JSON missing `findings` array".to_owned())?;

    let mut verdicts = Vec::new();
    let mut has_error = false;
    for finding in findings {
        let lint = finding
            .get("lint")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown");
        let severity = finding
            .get("severity")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("warning");
        if severity == "error" || severity == "deny" {
            has_error = true;
        }
        let file = finding
            .get("file")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let line = finding.get("line").and_then(serde_json::Value::as_u64);
        let column = finding.get("column").and_then(serde_json::Value::as_u64);
        let message = finding
            .get("message")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        verdicts.push(ParsedVerdict {
            tool: "cargo-octet".to_owned(),
            verdict: if severity == "error" || severity == "deny" {
                "failed".to_owned()
            } else {
                severity.to_owned()
            },
            summary: format!("{lint}: {message}"),
            file,
            line,
            column,
            byte_start: None,
            byte_end_exclusive: None,
            code: Some(lint.to_owned()),
        });
    }

    let overall_verdict = if findings.is_empty() {
        "passed"
    } else if has_error {
        "failed"
    } else {
        "warning"
    };
    verdicts.insert(
        0,
        ParsedVerdict {
            tool: "cargo-octet".to_owned(),
            verdict: overall_verdict.to_owned(),
            summary: format!("cargo-octet: {} finding(s)", findings.len()),
            file: None,
            line: None,
            column: None,
            byte_start: None,
            byte_end_exclusive: None,
            code: None,
        },
    );
    Ok(verdicts)
}

/// Parse `just proofs` JSON receipt.
pub(crate) fn parse_just_proofs(text: &str) -> Result<Vec<ParsedVerdict>, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| format!("invalid proofs JSON: {error}"))?;
    let verdict = if let Some(v) = value.get("verdict").and_then(serde_json::Value::as_str) {
        v.to_owned()
    } else if let Some(ok) = value.get("ok").and_then(serde_json::Value::as_bool) {
        if ok {
            "passed".to_owned()
        } else {
            "failed".to_owned()
        }
    } else if let Some(status) = value.get("status").and_then(serde_json::Value::as_str) {
        status.to_owned()
    } else {
        return Err("proofs JSON missing `verdict`, `ok`, or `status`".to_owned());
    };
    let summary = value
        .get("summary")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("just proofs: {verdict}"));
    Ok(vec![ParsedVerdict {
        tool: "just-proofs".to_owned(),
        verdict,
        summary,
        file: None,
        line: None,
        column: None,
        byte_start: None,
        byte_end_exclusive: None,
        code: None,
    }])
}

/// Deterministic 16-byte record ID from a domain-separated tag.
pub(crate) fn det_record_id(tag: &str) -> mneme_core::RecordId {
    let digest = sha2::Sha256::digest(tag.as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    mneme_core::RecordId::from_bytes(bytes)
}

/// Deterministic 16-byte revision ID from a domain-separated tag.
pub(crate) fn det_revision_id(tag: &str) -> mneme_core::RevisionId {
    let digest = sha2::Sha256::digest(tag.as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    mneme_core::RevisionId::from_bytes(bytes)
}

pub(crate) fn local_entity_ref(id: mneme_core::RecordId) -> mneme_core::Value {
    mneme_core::Value::record(
        mneme_core::Value::symbol("local-ref"),
        vec![id.to_value(), mneme_core::Value::symbol("entity")],
    )
}

pub(crate) fn local_relation_ref(id: mneme_core::RecordId) -> mneme_core::Value {
    mneme_core::Value::record(
        mneme_core::Value::symbol("local-ref"),
        vec![id.to_value(), mneme_core::Value::symbol("relation")],
    )
}

/// Build `RecordDraft`s for a `vein` clone report, keeping every mined clone
/// strictly `proposed` (`ast_clone_of` + `Proposal`).
pub(crate) fn build_vein_drafts(
    report: &VeinReport,
    existing: &[mneme_core::RecordEnvelope],
    scope: &mneme_core::ScopeId,
    next_sequence: u64,
) -> (Vec<mneme_store::RecordDraft>, VeinImportStats) {
    let existing_by_id: BTreeMap<mneme_core::RecordId, &mneme_core::RecordEnvelope> = existing
        .iter()
        .filter(|r| r.scope == *scope)
        .map(|r| (r.record_id, r))
        .collect();

    // Index existing code symbols by (repo, file, symbol_name/qname) so vein
    // clones attach to indexed code entities when already present.
    let mut indexed_symbols: BTreeMap<(String, String, String), mneme_core::RecordId> =
        BTreeMap::new();
    for rec in existing {
        if rec.scope != *scope || rec.kind != mneme_core::RecordKind::Entity {
            continue;
        }
        let Some(props) = rec
            .payload
            .get("properties")
            .and_then(mneme_core::Value::as_dictionary)
        else {
            continue;
        };
        let repo = props
            .get(&mneme_core::Value::symbol("repo"))
            .and_then(mneme_core::Value::as_string);
        let file = props
            .get(&mneme_core::Value::symbol("file"))
            .and_then(mneme_core::Value::as_string);
        let name = props
            .get(&mneme_core::Value::symbol("name"))
            .and_then(mneme_core::Value::as_string);
        let qname = props
            .get(&mneme_core::Value::symbol("qualified-name"))
            .and_then(mneme_core::Value::as_string);
        if let (Some(r), Some(f)) = (repo, file) {
            if let Some(n) = name {
                indexed_symbols.insert((r.to_owned(), f.to_owned(), n.to_owned()), rec.record_id);
            }
            if let Some(q) = qname {
                indexed_symbols.insert((r.to_owned(), f.to_owned(), q.to_owned()), rec.record_id);
            }
        }
    }

    let mut drafts = Vec::new();
    let mut emitted_ids = BTreeSet::new();
    let mut clone_relations = 0_u64;
    let mut proposals = 0_u64;

    let ctx = VeinBuildCtx {
        existing_by_id: &existing_by_id,
        indexed_symbols: &indexed_symbols,
        scope,
        next_sequence,
    };

    for m in &report.matches {
        let left_id = ensure_vein_unit(&ctx, &m.left, &mut emitted_ids, &mut drafts);
        let right_id = ensure_vein_unit(&ctx, &m.right, &mut emitted_ids, &mut drafts);
        let rel_id = det_record_id(&format!("code:rel:ast_clone_of:{left_id}:{right_id}"));
        if !existing_by_id.contains_key(&rel_id) && emitted_ids.insert(rel_id) {
            let exact = if m.exact_ast_match.is_empty() {
                "near-clone"
            } else {
                m.exact_ast_match.as_str()
            };
            let props = mneme_core::Value::symbol_dictionary([
                (
                    mneme_core::Symbol::from("containment"),
                    mneme_core::Value::string(format!("{:.4}", m.containment)),
                ),
                (
                    mneme_core::Symbol::from("exact-ast-match"),
                    mneme_core::Value::symbol(exact),
                ),
                (
                    mneme_core::Symbol::from("jaccard"),
                    mneme_core::Value::string(format!("{:.4}", m.jaccard)),
                ),
                (
                    mneme_core::Symbol::from("miner"),
                    mneme_core::Value::string("vein"),
                ),
                (
                    mneme_core::Symbol::from("shared-shingles"),
                    mneme_core::Value::string(m.shared_shingles.to_string()),
                ),
                // Strictly proposed: mined clones are never silently promoted.
                (
                    mneme_core::Symbol::from("status"),
                    mneme_core::Value::symbol("proposed"),
                ),
            ]);
            let payload = mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("relation-type"),
                    mneme_core::Value::symbol("ast_clone_of"),
                ),
                (mneme_core::Symbol::from("from"), local_entity_ref(left_id)),
                (mneme_core::Symbol::from("to"), local_entity_ref(right_id)),
                (mneme_core::Symbol::from("properties"), props),
            ]);
            drafts.push(mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Relation,
                record_id: rel_id,
                revision_id: det_revision_id(&format!("code:rev:{rel_id}:seq:{next_sequence}")),
                predecessor: None,
                scope: scope.clone(),
                payload,
            });
            clone_relations += 1;
        }

        let prop_id = det_record_id(&format!("code:proposal:ast_clone_of:{rel_id}"));
        if !existing_by_id.contains_key(&prop_id) && emitted_ids.insert(prop_id) {
            let rationale = format!(
                "vein AST clone candidate ({}/{}::{} <-> {}/{}::{}, jaccard={:.3}, containment={:.3})",
                m.left.repo,
                m.left.path,
                m.left.symbol,
                m.right.repo,
                m.right.path,
                m.right.symbol,
                m.jaccard,
                m.containment
            );
            let payload = mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("proposal-kind"),
                    mneme_core::Value::symbol("ast_clone_of"),
                ),
                (
                    mneme_core::Symbol::from("candidate"),
                    local_relation_ref(rel_id),
                ),
                (
                    mneme_core::Symbol::from("rationale"),
                    mneme_core::Value::string(rationale),
                ),
                (
                    mneme_core::Symbol::from("status"),
                    mneme_core::Value::symbol("proposed"),
                ),
            ]);
            drafts.push(mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Proposal,
                record_id: prop_id,
                revision_id: det_revision_id(&format!("code:rev:{prop_id}:seq:{next_sequence}")),
                predecessor: None,
                scope: scope.clone(),
                payload,
            });
            proposals += 1;
        }
    }

    (
        drafts,
        VeinImportStats {
            matches_read: report.matches.len() as u64,
            clone_relations,
            proposals,
        },
    )
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct VeinImportStats {
    pub(crate) matches_read: u64,
    pub(crate) clone_relations: u64,
    pub(crate) proposals: u64,
}

struct VeinBuildCtx<'a> {
    existing_by_id: &'a BTreeMap<mneme_core::RecordId, &'a mneme_core::RecordEnvelope>,
    indexed_symbols: &'a BTreeMap<(String, String, String), mneme_core::RecordId>,
    scope: &'a mneme_core::ScopeId,
    next_sequence: u64,
}

fn ensure_vein_repo(
    ctx: &VeinBuildCtx<'_>,
    repo_name: &str,
    emitted_ids: &mut BTreeSet<mneme_core::RecordId>,
    drafts: &mut Vec<mneme_store::RecordDraft>,
) -> mneme_core::RecordId {
    let rid = det_record_id(&format!("code:repo:{repo_name}"));
    if !ctx.existing_by_id.contains_key(&rid) && emitted_ids.insert(rid) {
        let props = mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("external-id"),
                mneme_core::Value::string(format!("code:repo:{repo_name}")),
            ),
            (
                mneme_core::Symbol::from("repo"),
                mneme_core::Value::string(repo_name.to_owned()),
            ),
        ]);
        let payload = mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol("repo"),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(repo_name.to_owned()),
            ),
            (mneme_core::Symbol::from("properties"), props),
        ]);
        drafts.push(mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: rid,
            revision_id: det_revision_id(&format!("code:rev:{rid}:seq:{}", ctx.next_sequence)),
            predecessor: None,
            scope: ctx.scope.clone(),
            payload,
        });
    }
    rid
}

fn ensure_vein_unit(
    ctx: &VeinBuildCtx<'_>,
    u: &VeinCodeUnitRef,
    emitted_ids: &mut BTreeSet<mneme_core::RecordId>,
    drafts: &mut Vec<mneme_store::RecordDraft>,
) -> mneme_core::RecordId {
    let repo_id = ensure_vein_repo(ctx, &u.repo, emitted_ids, drafts);
    let unit_id = ctx
        .indexed_symbols
        .get(&(u.repo.clone(), u.path.clone(), u.symbol.clone()))
        .copied()
        .unwrap_or_else(|| {
            det_record_id(&format!(
                "code:unit:{}:{}:{}:{}",
                u.repo, u.path, u.symbol, u.blake3
            ))
        });
    if !ctx.existing_by_id.contains_key(&unit_id) && emitted_ids.insert(unit_id) {
        let label = format!("{}/{}::{}", u.repo, u.path, u.symbol);
        let mut prop_entries = vec![
            (
                mneme_core::Symbol::from("blake3"),
                mneme_core::Value::string(u.blake3.clone()),
            ),
            (
                mneme_core::Symbol::from("file"),
                mneme_core::Value::string(u.path.clone()),
            ),
            (
                mneme_core::Symbol::from("repo"),
                mneme_core::Value::string(u.repo.clone()),
            ),
            (
                mneme_core::Symbol::from("symbol"),
                mneme_core::Value::string(u.symbol.clone()),
            ),
        ];
        if let Ok(end_line) = i64::try_from(u.end_line) {
            prop_entries.push((
                mneme_core::Symbol::from("end-line"),
                mneme_core::Value::integer(end_line),
            ));
        }
        if let Ok(start_line) = i64::try_from(u.start_line) {
            prop_entries.push((
                mneme_core::Symbol::from("start-line"),
                mneme_core::Value::integer(start_line),
            ));
        }
        if let Ok(token_count) = i64::try_from(u.token_count) {
            prop_entries.push((
                mneme_core::Symbol::from("token-count"),
                mneme_core::Value::integer(token_count),
            ));
        }
        let props = mneme_core::Value::symbol_dictionary(prop_entries);
        let payload = mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol("code_unit"),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(label),
            ),
            (mneme_core::Symbol::from("properties"), props),
        ]);
        drafts.push(mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: unit_id,
            revision_id: det_revision_id(&format!("code:rev:{unit_id}:seq:{}", ctx.next_sequence)),
            predecessor: None,
            scope: ctx.scope.clone(),
            payload,
        });
    }
    let in_repo_id = det_record_id(&format!("code:rel:in_repo:{unit_id}:{repo_id}"));
    if !ctx.existing_by_id.contains_key(&in_repo_id) && emitted_ids.insert(in_repo_id) {
        let payload = mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("relation-type"),
                mneme_core::Value::symbol("in_repo"),
            ),
            (mneme_core::Symbol::from("from"), local_entity_ref(unit_id)),
            (mneme_core::Symbol::from("to"), local_entity_ref(repo_id)),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::symbol_dictionary([]),
            ),
        ]);
        drafts.push(mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Relation,
            record_id: in_repo_id,
            revision_id: det_revision_id(&format!(
                "code:rev:{in_repo_id}:seq:{}",
                ctx.next_sequence
            )),
            predecessor: None,
            scope: ctx.scope.clone(),
            payload,
        });
    }
    unit_id
}

/// Build `RecordDraft`s (`Episode` + `Entity` + optional `Relation`) for
/// `oracle_verdict` records.
pub(crate) fn build_oracle_verdict_drafts(
    verdicts: &[ParsedVerdict],
    existing: &[mneme_core::RecordEnvelope],
    scope: &mneme_core::ScopeId,
    repo_name: Option<&str>,
    git_rev: Option<&str>,
    timestamp: mneme_core::Timestamp,
    next_sequence: u64,
) -> (Vec<mneme_store::RecordDraft>, u64) {
    let mut existing_ids: BTreeSet<mneme_core::RecordId> = existing
        .iter()
        .filter(|r| r.scope == *scope)
        .map(|r| r.record_id)
        .collect();

    // Map (path -> (file_entity_id, source_pin)) for linking verdicts to files.
    let mut file_entities: BTreeMap<String, mneme_core::RecordId> = BTreeMap::new();
    let mut source_pins: BTreeMap<String, mneme_core::SourcePin> = BTreeMap::new();
    for rec in existing {
        if rec.scope != *scope {
            continue;
        }
        if rec.kind == mneme_core::RecordKind::Entity
            && rec
                .payload
                .get("entity-type")
                .and_then(mneme_core::Value::as_symbol)
                == Some(&mneme_core::Symbol::from("file"))
            && let Some(props) = rec
                .payload
                .get("properties")
                .and_then(mneme_core::Value::as_dictionary)
        {
            let matches_repo = repo_name.is_none_or(|wanted| {
                props
                    .get(&mneme_core::Value::symbol("repo"))
                    .and_then(mneme_core::Value::as_string)
                    == Some(wanted)
            });
            if matches_repo
                && let Some(path) = props
                    .get(&mneme_core::Value::symbol("path"))
                    .and_then(mneme_core::Value::as_string)
            {
                file_entities.insert(path.to_owned(), rec.record_id);
            }
        } else if rec.kind == mneme_core::RecordKind::SourceRevision
            && let Some(hint) = rec
                .payload
                .get("path-hint")
                .and_then(mneme_core::Value::as_string)
        {
            let rel_path = match repo_name {
                Some(repo) => hint.strip_prefix(&format!("{repo}/")).unwrap_or(hint),
                None => hint.split_once('/').map_or(hint, |(_, tail)| tail),
            };
            source_pins.insert(
                rel_path.to_owned(),
                mneme_core::SourcePin::new(rec.record_id, rec.revision_id),
            );
            source_pins.insert(
                hint.to_owned(),
                mneme_core::SourcePin::new(rec.record_id, rec.revision_id),
            );
        }
    }

    let mut drafts = Vec::new();
    let mut verdict_count = 0_u64;

    for (idx, v) in verdicts.iter().enumerate() {
        let rev_tag = git_rev.unwrap_or("unpinned");
        let file_tag = v.file.as_deref().unwrap_or("");
        let line_tag = v.line.map_or_else(String::new, |n| n.to_string());
        let code_tag = v.code.as_deref().unwrap_or("");
        let seed = format!(
            "oracle:{}:{}:{rev_tag}:{file_tag}:{line_tag}:{code_tag}:{}:{idx}",
            v.tool, v.verdict, v.summary
        );
        let ep_id = det_record_id(&format!("ep:{seed}"));
        let ent_id = det_record_id(&format!("ent:{seed}"));
        if existing_ids.contains(&ep_id) || existing_ids.contains(&ent_id) {
            continue;
        }
        existing_ids.insert(ep_id);
        existing_ids.insert(ent_id);

        let occurred = mneme_core::ValidTime::instant(timestamp).to_value();

        let mut ep_entries = vec![
            (
                mneme_core::Symbol::from("actor"),
                mneme_core::Value::string(v.tool.clone()),
            ),
            (
                mneme_core::Symbol::from("episode-type"),
                mneme_core::Value::symbol("oracle_verdict"),
            ),
            (mneme_core::Symbol::from("occurred"), occurred),
            (
                mneme_core::Symbol::from("summary"),
                mneme_core::Value::string(v.summary.clone()),
            ),
            (
                mneme_core::Symbol::from("oracle-kind"),
                mneme_core::Value::symbol(v.tool.clone()),
            ),
            (
                mneme_core::Symbol::from("verdict"),
                mneme_core::Value::symbol(v.verdict.clone()),
            ),
        ];
        if let Some(pin) = v.file.as_deref().and_then(|f| source_pins.get(f)) {
            ep_entries.push((mneme_core::Symbol::from("source"), pin.to_value()));
        }
        if let Some(rev) = git_rev {
            ep_entries.push((
                mneme_core::Symbol::from("git-rev"),
                mneme_core::Value::string(rev.to_owned()),
            ));
        }
        if let Some(file) = &v.file {
            ep_entries.push((
                mneme_core::Symbol::from("target-file"),
                mneme_core::Value::string(file.clone()),
            ));
        }
        if let (Some(start), Some(end_excl)) = (v.byte_start, v.byte_end_exclusive)
            && end_excl > start
            && let Ok(span) = mneme_core::SourceSpan::new(start, end_excl - 1)
        {
            ep_entries.push((mneme_core::Symbol::from("span"), span.to_value()));
        }
        drafts.push(mneme_store::RecordDraft {
            schema_version: 2,
            kind: mneme_core::RecordKind::Episode,
            record_id: ep_id,
            revision_id: det_revision_id(&format!("code:rev:{ep_id}:seq:{next_sequence}")),
            predecessor: None,
            scope: scope.clone(),
            payload: mneme_core::Payload::new(ep_entries),
        });

        let mut props = vec![
            (
                mneme_core::Symbol::from("episode-id"),
                mneme_core::Value::string(ep_id.to_hex()),
            ),
            (
                mneme_core::Symbol::from("oracle-kind"),
                mneme_core::Value::symbol(v.tool.clone()),
            ),
            (
                mneme_core::Symbol::from("summary"),
                mneme_core::Value::string(v.summary.clone()),
            ),
            (
                mneme_core::Symbol::from("verdict"),
                mneme_core::Value::symbol(v.verdict.clone()),
            ),
        ];
        if let Some(rev) = git_rev {
            props.push((
                mneme_core::Symbol::from("git-rev"),
                mneme_core::Value::string(rev.to_owned()),
            ));
        }
        if let Some(file) = &v.file {
            props.push((
                mneme_core::Symbol::from("file"),
                mneme_core::Value::string(file.clone()),
            ));
        }
        if let Some(line) = v.line
            && let Ok(line_i64) = i64::try_from(line)
        {
            props.push((
                mneme_core::Symbol::from("line"),
                mneme_core::Value::integer(line_i64),
            ));
        }
        if let Some(col) = v.column
            && let Ok(col_i64) = i64::try_from(col)
        {
            props.push((
                mneme_core::Symbol::from("column"),
                mneme_core::Value::integer(col_i64),
            ));
        }
        if let Some(code) = &v.code {
            props.push((
                mneme_core::Symbol::from("code"),
                mneme_core::Value::string(code.clone()),
            ));
        }
        let label = match &v.file {
            Some(file) => format!("{}: {} ({file})", v.tool, v.verdict),
            None => format!("{}: {}", v.tool, v.verdict),
        };
        drafts.push(mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: ent_id,
            revision_id: det_revision_id(&format!("code:rev:{ent_id}:seq:{next_sequence}")),
            predecessor: None,
            scope: scope.clone(),
            payload: mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("entity-type"),
                    mneme_core::Value::symbol("oracle_verdict"),
                ),
                (
                    mneme_core::Symbol::from("label"),
                    mneme_core::Value::string(label),
                ),
                (
                    mneme_core::Symbol::from("properties"),
                    mneme_core::Value::symbol_dictionary(props),
                ),
            ]),
        });

        if let Some(file) = v.file.as_deref()
            && let Some(&target_id) = file_entities.get(file)
        {
            let rel_id = det_record_id(&format!("code:rel:oracle_verdict:{ent_id}:{target_id}"));
            if !existing_ids.contains(&rel_id) {
                existing_ids.insert(rel_id);
                drafts.push(mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Relation,
                    record_id: rel_id,
                    revision_id: det_revision_id(&format!("code:rev:{rel_id}:seq:{next_sequence}")),
                    predecessor: None,
                    scope: scope.clone(),
                    payload: mneme_core::Payload::new([
                        (
                            mneme_core::Symbol::from("relation-type"),
                            mneme_core::Value::symbol("oracle_verdict"),
                        ),
                        (mneme_core::Symbol::from("from"), local_entity_ref(ent_id)),
                        (mneme_core::Symbol::from("to"), local_entity_ref(target_id)),
                        (
                            mneme_core::Symbol::from("properties"),
                            mneme_core::Value::symbol_dictionary([(
                                mneme_core::Symbol::from("verdict"),
                                mneme_core::Value::symbol(v.verdict.clone()),
                            )]),
                        ),
                    ]),
                });
            }
        }
        verdict_count += 1;
    }

    (drafts, verdict_count)
}

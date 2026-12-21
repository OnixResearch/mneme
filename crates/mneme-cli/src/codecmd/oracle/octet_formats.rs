//! Parsers and format detection for `cargo-octet` JSON outputs:
//! - `octet.guard.batch.v1` (`cargo-octet guard <dir> --output-format json`)
//! - `octet.guard.v1` (`cargo-octet guard <file> --output-format json`)
//! - legacy `cargo-octet` (`baseline` / `check --output-format json`)
//! - `octet-seams/v1` (`cargo-octet seams --output-format json`), both as
//!   deduplicated [`VeinReport`] clone matches (`import-clones` / `ingest-oracle`
//!   auto & vein) and as [`ParsedVerdict`] findings (`ingest-oracle --kind cargo-octet`).

use super::{
    InputFormat, ParsedVerdict, VeinCloneMatch, VeinCodeUnitRef, VeinReport, VerdictLocation,
    json_str_or,
};

const OCTET_GUARD_SCHEMA_V1: &str = "octet.guard.v1";
const OCTET_GUARD_BATCH_SCHEMA_V1: &str = "octet.guard.batch.v1";
const OCTET_SEAMS_SCHEMA_V1: &str = "octet-seams/v1";

#[derive(Clone, Copy, PartialEq, Eq)]
enum FindingLevel {
    Error,
    NonError,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BatchStatus {
    Clean,
    Warning,
    Failed,
}

impl BatchStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Clean => "passed",
            Self::Warning => "warning",
            Self::Failed => "failed",
        }
    }

    fn record(self, level: FindingLevel) -> Self {
        match (self, level) {
            (Self::Failed, _) | (_, FindingLevel::Error) => Self::Failed,
            (Self::Clean | Self::Warning, FindingLevel::NonError) => Self::Warning,
        }
    }
}

pub(super) fn is_octet_guard_batch(value: &serde_json::Value) -> bool {
    value.get("schema").and_then(serde_json::Value::as_str) == Some(OCTET_GUARD_BATCH_SCHEMA_V1)
}

pub(super) fn is_octet_guard_single(value: &serde_json::Value) -> bool {
    value.get("schema").and_then(serde_json::Value::as_str) == Some(OCTET_GUARD_SCHEMA_V1)
}

pub(super) fn is_octet_seams(value: &serde_json::Value) -> bool {
    value
        .get("schema_version")
        .and_then(serde_json::Value::as_str)
        == Some(OCTET_SEAMS_SCHEMA_V1)
}

pub(super) fn detect_octet_or_seams_format(value: &serde_json::Value) -> Option<InputFormat> {
    if is_octet_seams(value) {
        return Some(InputFormat::Vein);
    }
    if is_octet_guard_batch(value)
        || is_octet_guard_single(value)
        || value.get("findings").is_some()
    {
        return Some(InputFormat::CargoOctet);
    }
    None
}

pub(super) fn parse_cargo_octet_json(text: &str) -> Result<Vec<ParsedVerdict>, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| format!("invalid cargo-octet JSON: {error}"))?;
    if is_octet_guard_batch(&value) {
        return parse_octet_guard_batch(&value);
    }
    if is_octet_seams(&value) {
        return parse_octet_seams_verdicts(&value);
    }
    parse_octet_flat_findings(&value)
}

fn parse_octet_guard_batch(value: &serde_json::Value) -> Result<Vec<ParsedVerdict>, String> {
    let files = value
        .get("files")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "cargo-octet guard batch JSON missing `files` array".to_owned())?;
    let mut verdicts = Vec::new();
    let mut status = initial_batch_status(value);
    for file_entry in files {
        append_guard_batch_file(file_entry, &mut verdicts, &mut status)?;
    }
    let finding_count = verdicts.len();
    verdicts.insert(0, octet_summary_verdict(status, finding_count));
    Ok(verdicts)
}

fn initial_batch_status(value: &serde_json::Value) -> BatchStatus {
    if value
        .get("error_count")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0)
        > 0
    {
        BatchStatus::Failed
    } else {
        BatchStatus::Clean
    }
}

fn append_guard_batch_file(
    file_entry: &serde_json::Value,
    verdicts: &mut Vec<ParsedVerdict>,
    status: &mut BatchStatus,
) -> Result<(), String> {
    let default_file = json_file_path(file_entry);
    let findings = file_entry
        .get("findings")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "cargo-octet guard batch file entry missing `findings` array".to_owned())?;
    for finding in findings {
        let (verdict, level) = octet_finding_verdict(finding, default_file);
        *status = status.record(level);
        verdicts.push(verdict);
    }
    Ok(())
}

fn parse_octet_flat_findings(value: &serde_json::Value) -> Result<Vec<ParsedVerdict>, String> {
    let findings = value
        .get("findings")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "cargo-octet JSON missing `findings` array".to_owned())?;
    let default_file = json_file_path(value);
    let mut verdicts = Vec::with_capacity(findings.len().saturating_add(1));
    let mut status = BatchStatus::Clean;
    for finding in findings {
        let (verdict, level) = octet_finding_verdict(finding, default_file);
        status = status.record(level);
        verdicts.push(verdict);
    }
    verdicts.insert(0, octet_summary_verdict(status, findings.len()));
    Ok(verdicts)
}

fn parse_octet_seams_verdicts(value: &serde_json::Value) -> Result<Vec<ParsedVerdict>, String> {
    let diagnostics = value
        .get("diagnostics")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "octet-seams JSON missing `diagnostics` array".to_owned())?;
    let mut verdicts = Vec::with_capacity(diagnostics.len().saturating_add(1));
    let mut status = BatchStatus::Clean;
    for diagnostic in diagnostics {
        let (verdict, level) = seams_diagnostic_verdict(diagnostic);
        status = status.record(level);
        verdicts.push(verdict);
    }
    verdicts.insert(0, octet_summary_verdict(status, diagnostics.len()));
    Ok(verdicts)
}

fn octet_finding_verdict(
    finding: &serde_json::Value,
    default_file: Option<&str>,
) -> (ParsedVerdict, FindingLevel) {
    let code = finding_code(finding);
    let severity = json_str_or(finding, ("severity", "warning"));
    let level = finding_level(severity);
    let message = json_str_or(finding, ("message", ""));
    let mut verdict = octet_verdict(severity, level, format!("{code}: {message}"));
    verdict.code = Some(code.to_owned());
    let location = VerdictLocation {
        file: json_file_path(finding).or(default_file).map(str::to_owned),
        line: finding.get("line").and_then(serde_json::Value::as_u64),
        column: finding.get("column").and_then(serde_json::Value::as_u64),
        byte_start: None,
        byte_end_exclusive: None,
    };
    (verdict.at(location), level)
}

fn seams_diagnostic_verdict(diagnostic: &serde_json::Value) -> (ParsedVerdict, FindingLevel) {
    let code = finding_code(diagnostic);
    let severity = json_str_or(diagnostic, ("severity", "note"));
    let level = finding_level(severity);
    let message = json_str_or(diagnostic, ("message", ""));
    let mut verdict = octet_verdict(severity, level, format!("{code}: {message}"));
    verdict.code = Some(code.to_owned());
    let location = VerdictLocation {
        file: json_file_path(diagnostic).map(str::to_owned),
        line: diagnostic
            .get("start_line")
            .or_else(|| diagnostic.get("line"))
            .and_then(serde_json::Value::as_u64),
        column: diagnostic
            .get("start_column")
            .or_else(|| diagnostic.get("column"))
            .and_then(serde_json::Value::as_u64),
        byte_start: None,
        byte_end_exclusive: None,
    };
    (verdict.at(location), level)
}

fn finding_code(finding: &serde_json::Value) -> &str {
    finding
        .get("lint")
        .or_else(|| finding.get("rule_id"))
        .or_else(|| finding.get("rule"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("unknown")
}

fn json_file_path(value: &serde_json::Value) -> Option<&str> {
    value
        .get("file")
        .or_else(|| value.get("path"))
        .and_then(serde_json::Value::as_str)
}

fn finding_level(severity: &str) -> FindingLevel {
    if severity == "error" || severity == "deny" {
        FindingLevel::Error
    } else {
        FindingLevel::NonError
    }
}

fn octet_verdict(severity: &str, level: FindingLevel, summary: String) -> ParsedVerdict {
    let label = match level {
        FindingLevel::Error => "failed",
        FindingLevel::NonError => severity,
    };
    ParsedVerdict::new("cargo-octet", (label.to_owned(), summary))
}

fn octet_summary_verdict(status: BatchStatus, finding_count: usize) -> ParsedVerdict {
    ParsedVerdict::new(
        "cargo-octet",
        (
            status.as_str().to_owned(),
            format!("cargo-octet: {finding_count} finding(s)"),
        ),
    )
}

pub(super) fn parse_vein_or_seams_report(text: &str) -> Result<VeinReport, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| format!("invalid vein clone JSON: {error}"))?;
    if is_octet_seams(&value) {
        return parse_octet_seams_report(&value);
    }
    serde_json::from_value::<VeinReport>(value)
        .map_err(|error| format!("invalid vein clone JSON: {error}"))
}

type UnitIdentity = (String, String, String);
type ClonePairKey = (UnitIdentity, UnitIdentity);

struct SeamsCloneCandidate {
    primary: VeinCodeUnitRef,
    counterpart: VeinCodeUnitRef,
    jaccard: f64,
    containment: f64,
    shared_shingles: u64,
    exact_ast_match: String,
}

fn parse_octet_seams_report(value: &serde_json::Value) -> Result<VeinReport, String> {
    let diagnostics = value
        .get("diagnostics")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "octet-seams JSON missing `diagnostics` array".to_owned())?;
    let mut matches = Vec::new();
    let mut seen: std::collections::BTreeMap<ClonePairKey, usize> =
        std::collections::BTreeMap::new();
    for diagnostic in diagnostics {
        let Some(candidate) = seams_clone_candidate(diagnostic) else {
            continue;
        };
        insert_or_merge_clone(&mut matches, &mut seen, candidate);
    }
    Ok(VeinReport {
        matches,
        clusters: Vec::new(),
        structural_type_clusters: Vec::new(),
    })
}

fn seams_clone_candidate(diagnostic: &serde_json::Value) -> Option<SeamsCloneCandidate> {
    let path = non_empty_str(diagnostic, "path")?;
    let counterpart_path = non_empty_str(diagnostic, "counterpart_path")?;
    let counterpart_symbol = non_empty_str(diagnostic, "counterpart_symbol")?;
    let repo = json_str_or(diagnostic, ("repo", ""));
    let symbol = json_str_or(diagnostic, ("symbol", ""));
    let start_line = diagnostic
        .get("start_line")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let end_line = diagnostic
        .get("end_line")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(start_line);
    let counterpart_repo = diagnostic
        .get("counterpart_repo")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(repo);
    let counterpart_start_line = diagnostic
        .get("counterpart_start_line")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let jaccard = diagnostic
        .get("jaccard")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0);
    let containment = diagnostic
        .get("containment")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(jaccard);
    let shared_shingles = diagnostic
        .get("shared_shingles")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let exact_ast_match = seams_exact_match_label(json_str_or(diagnostic, ("rule_id", "")));

    Some(SeamsCloneCandidate {
        primary: build_seams_unit(repo, path, symbol, (start_line, end_line)),
        counterpart: build_seams_unit(
            counterpart_repo,
            counterpart_path,
            counterpart_symbol,
            (counterpart_start_line, counterpart_start_line),
        ),
        jaccard,
        containment,
        shared_shingles,
        exact_ast_match,
    })
}

fn build_seams_unit(repo: &str, path: &str, symbol: &str, lines: (u64, u64)) -> VeinCodeUnitRef {
    let (start_line, end_line) = lines;
    VeinCodeUnitRef {
        repo: repo.to_owned(),
        path: path.to_owned(),
        symbol: symbol.to_owned(),
        start_line,
        end_line,
        token_count: 0,
        blake3: String::new(),
    }
}

fn non_empty_str<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .filter(|text| !text.is_empty())
}

fn seams_exact_match_label(rule_id: &str) -> String {
    let trimmed = rule_id.strip_prefix("vein/").unwrap_or(rule_id);
    if trimmed.is_empty() {
        "near-clone".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn insert_or_merge_clone(
    matches: &mut Vec<VeinCloneMatch>,
    seen: &mut std::collections::BTreeMap<ClonePairKey, usize>,
    candidate: SeamsCloneCandidate,
) {
    let (left, right, key) = canonicalize_pair(candidate.primary, candidate.counterpart);
    if let Some(&existing_idx) = seen.get(&key) {
        if let Some(existing) = matches.get_mut(existing_idx) {
            merge_unit_lines(&mut existing.left, &left);
            merge_unit_lines(&mut existing.right, &right);
            if candidate.jaccard > existing.jaccard {
                existing.jaccard = candidate.jaccard;
            }
            if candidate.containment > existing.containment {
                existing.containment = candidate.containment;
            }
        }
        return;
    }
    let idx = matches.len();
    seen.insert(key, idx);
    matches.push(VeinCloneMatch {
        jaccard: candidate.jaccard,
        containment: candidate.containment,
        shared_shingles: candidate.shared_shingles,
        exact_ast_match: candidate.exact_ast_match,
        left,
        right,
    });
}

fn canonicalize_pair(
    first: VeinCodeUnitRef,
    second: VeinCodeUnitRef,
) -> (VeinCodeUnitRef, VeinCodeUnitRef, ClonePairKey) {
    let first_order = unit_sort_key(&first);
    let second_order = unit_sort_key(&second);
    if first_order <= second_order {
        let key = (unit_identity(&first), unit_identity(&second));
        (first, second, key)
    } else {
        let key = (unit_identity(&second), unit_identity(&first));
        (second, first, key)
    }
}

fn unit_identity(unit: &VeinCodeUnitRef) -> UnitIdentity {
    (unit.repo.clone(), unit.path.clone(), unit.symbol.clone())
}

fn unit_sort_key(unit: &VeinCodeUnitRef) -> (&str, &str, &str, u64) {
    (
        unit.repo.as_str(),
        unit.path.as_str(),
        unit.symbol.as_str(),
        unit.start_line,
    )
}

fn merge_unit_lines(dst: &mut VeinCodeUnitRef, src: &VeinCodeUnitRef) {
    if dst.start_line == 0 && src.start_line > 0 {
        dst.start_line = src.start_line;
    }
    if src.end_line > dst.end_line {
        dst.end_line = src.end_line;
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        InputFormat, build_vein_drafts, detect_format, parse_cargo_octet, parse_vein_report,
    };

    #[test]
    fn oracle_guard_batch_v1_flattens_live_and_path_rule_findings() -> Result<(), String> {
        let payload = serde_json::json!({
            "schema": "octet.guard.batch.v1",
            "files_scanned": 775,
            "elapsed_ms": 1507,
            "finding_count": 2,
            "error_count": 0,
            "applied_fixes": 0,
            "files": [
                {
                    "schema": "octet.guard.v1",
                    "file": "crates/mneme-cli/src/implementationcmd/verify.rs",
                    "findings": [
                        {
                            "rule_id": "octet.guard.function_length",
                            "severity": "warning",
                            "line": 207,
                            "column": 4,
                            "message": "function is 71 lines long",
                            "symbol": "resolve_execution_paths"
                        }
                    ]
                },
                {
                    "path": "crates/foo/src/bar.rs",
                    "findings": [
                        {
                            "rule": "octet.guard.raw_bool_parameter",
                            "severity": "warning",
                            "line": 42,
                            "column": 8,
                            "message": "avoid raw bool parameter"
                        }
                    ]
                }
            ]
        });
        let raw = serde_json::to_string(&payload).map_err(|e| e.to_string())?;

        assert_eq!(detect_format(&raw)?, InputFormat::CargoOctet);
        let verdicts = parse_cargo_octet(&raw)?;
        assert_eq!(verdicts.len(), 3);
        assert_eq!(verdicts[0].tool, "cargo-octet");
        assert_eq!(verdicts[0].verdict, "warning");
        assert_eq!(verdicts[0].summary, "cargo-octet: 2 finding(s)");

        assert_eq!(
            verdicts[1].file.as_deref(),
            Some("crates/mneme-cli/src/implementationcmd/verify.rs")
        );
        assert_eq!(verdicts[1].line, Some(207));
        assert_eq!(verdicts[1].column, Some(4));
        assert_eq!(
            verdicts[1].code.as_deref(),
            Some("octet.guard.function_length")
        );
        assert_eq!(verdicts[1].verdict, "warning");

        assert_eq!(verdicts[2].file.as_deref(), Some("crates/foo/src/bar.rs"));
        assert_eq!(verdicts[2].line, Some(42));
        assert_eq!(verdicts[2].column, Some(8));
        assert_eq!(
            verdicts[2].code.as_deref(),
            Some("octet.guard.raw_bool_parameter")
        );
        assert_eq!(verdicts[2].verdict, "warning");
        Ok(())
    }

    #[test]
    fn oracle_guard_batch_v1_zero_findings_passes() -> Result<(), String> {
        let payload = serde_json::json!({
            "schema": "octet.guard.batch.v1",
            "files_scanned": 12,
            "elapsed_ms": 8,
            "finding_count": 0,
            "error_count": 0,
            "applied_fixes": 0,
            "files": []
        });
        let raw = serde_json::to_string(&payload).map_err(|e| e.to_string())?;

        assert_eq!(detect_format(&raw)?, InputFormat::CargoOctet);
        let verdicts = parse_cargo_octet(&raw)?;
        assert_eq!(verdicts.len(), 1);
        assert_eq!(verdicts[0].verdict, "passed");
        assert_eq!(verdicts[0].summary, "cargo-octet: 0 finding(s)");
        Ok(())
    }

    #[test]
    fn oracle_guard_batch_v1_error_finding_fails() -> Result<(), String> {
        let payload = serde_json::json!({
            "schema": "octet.guard.batch.v1",
            "files_scanned": 1,
            "elapsed_ms": 4,
            "finding_count": 1,
            "error_count": 1,
            "applied_fixes": 0,
            "files": [
                {
                    "schema": "octet.guard.v1",
                    "file": "crates/mneme-cli/src/codecmd/oracle.rs",
                    "findings": [
                        {
                            "rule_id": "octet.guard.no_unwrap",
                            "severity": "error",
                            "line": 12,
                            "column": 15,
                            "message": "unwrap is banned"
                        }
                    ]
                }
            ]
        });
        let raw = serde_json::to_string(&payload).map_err(|e| e.to_string())?;

        let verdicts = parse_cargo_octet(&raw)?;
        assert_eq!(verdicts.len(), 2);
        assert_eq!(verdicts[0].verdict, "failed");
        assert_eq!(verdicts[1].verdict, "failed");
        assert_eq!(verdicts[1].code.as_deref(), Some("octet.guard.no_unwrap"));
        assert_eq!(
            verdicts[1].file.as_deref(),
            Some("crates/mneme-cli/src/codecmd/oracle.rs")
        );
        assert_eq!(verdicts[1].line, Some(12));
        assert_eq!(verdicts[1].column, Some(15));
        Ok(())
    }

    #[test]
    fn oracle_guard_v1_single_file_inherits_top_level_file() -> Result<(), String> {
        let payload = serde_json::json!({
            "schema": "octet.guard.v1",
            "file": "crates/mneme-cli/src/implementationcmd/verify.rs",
            "elapsed_ms": 13,
            "finding_count": 1,
            "applied_fixes": 0,
            "findings": [
                {
                    "rule_id": "octet.guard.function_length",
                    "severity": "warning",
                    "line": 207,
                    "column": 4,
                    "message": "function is 71 lines long"
                }
            ]
        });
        let raw = serde_json::to_string(&payload).map_err(|e| e.to_string())?;

        assert_eq!(detect_format(&raw)?, InputFormat::CargoOctet);
        let verdicts = parse_cargo_octet(&raw)?;
        assert_eq!(verdicts.len(), 2);
        assert_eq!(verdicts[0].verdict, "warning");
        assert_eq!(
            verdicts[1].file.as_deref(),
            Some("crates/mneme-cli/src/implementationcmd/verify.rs")
        );
        assert_eq!(
            verdicts[1].code.as_deref(),
            Some("octet.guard.function_length")
        );
        Ok(())
    }

    #[test]
    fn oracle_seams_v1_auto_detects_deduplicates_clones_and_stays_proposed() -> Result<(), String> {
        let payload = serde_json::json!({
            "schema_version": "octet-seams/v1",
            "cross_repo": "include-same-repo",
            "files_scanned": 56,
            "rule_counts": { "vein/near-clone": 2, "vein/type-shape-clone": 2 },
            "diagnostics": [
                {
                    "rule_id": "vein/near-clone",
                    "severity": "note",
                    "repo": "src",
                    "path": "vault.rs",
                    "start_line": 241,
                    "end_line": 244,
                    "symbol": "NoteIndex::note_tags",
                    "counterpart_repo": "src",
                    "counterpart_path": "vault.rs",
                    "counterpart_symbol": "NoteIndex::aliases",
                    "counterpart_start_line": 247,
                    "jaccard": 0.7872,
                    "message": "method `NoteIndex::note_tags` is a near clone of `NoteIndex::aliases`"
                },
                {
                    "rule_id": "vein/near-clone",
                    "severity": "note",
                    "repo": "src",
                    "path": "vault.rs",
                    "start_line": 247,
                    "end_line": 250,
                    "symbol": "NoteIndex::aliases",
                    "counterpart_repo": "src",
                    "counterpart_path": "vault.rs",
                    "counterpart_symbol": "NoteIndex::note_tags",
                    "counterpart_start_line": 241,
                    "jaccard": 0.7872,
                    "message": "method `NoteIndex::aliases` is a near clone of `NoteIndex::note_tags`"
                },
                {
                    "rule_id": "vein/type-shape-clone",
                    "severity": "note",
                    "repo": "src",
                    "path": "vault/imports.rs",
                    "start_line": 99,
                    "end_line": 99,
                    "symbol": "Omitted",
                    "counterpart_repo": "src",
                    "counterpart_path": "vault/imports.rs",
                    "counterpart_symbol": "Failure",
                    "counterpart_start_line": 106,
                    "jaccard": 1.0,
                    "message": "struct `Omitted` has the same structural shape as `Failure`"
                },
                {
                    "rule_id": "octet.seams.non_clone_diagnostic",
                    "severity": "warning",
                    "repo": "src",
                    "path": "vault.rs",
                    "start_line": 10,
                    "end_line": 12,
                    "symbol": "standalone",
                    "message": "diagnostic without counterpart is skipped for clone import"
                }
            ]
        });
        let raw = serde_json::to_string(&payload).map_err(|e| e.to_string())?;

        assert_eq!(detect_format(&raw)?, InputFormat::Vein);
        let report = parse_vein_report(&raw)?;
        assert_eq!(report.matches.len(), 2);

        let first = &report.matches[0];
        assert_eq!(first.exact_ast_match, "near-clone");
        assert_eq!(first.left.symbol, "NoteIndex::aliases");
        assert_eq!(first.left.start_line, 247);
        assert_eq!(first.left.end_line, 250);
        assert_eq!(first.right.symbol, "NoteIndex::note_tags");
        assert_eq!(first.right.start_line, 241);
        assert_eq!(first.right.end_line, 244);

        let second = &report.matches[1];
        assert_eq!(second.exact_ast_match, "type-shape-clone");
        assert_eq!(second.left.symbol, "Failure");
        assert_eq!(second.right.symbol, "Omitted");

        let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "seams-test")
            .map_err(|error| format!("scope construction failed: {error}"))?;
        let (drafts, stats) = build_vein_drafts(&report, &[], &scope, 1);
        assert_eq!(stats.matches_read, 2);
        assert_eq!(stats.clone_relations, 2);
        assert_eq!(stats.proposals, 2);
        let mut ast_clone_relations = 0_usize;
        let mut proposals = 0_usize;
        for draft in &drafts {
            assert_ne!(draft.kind, mneme_core::RecordKind::Assertion);
            if draft.kind == mneme_core::RecordKind::Relation
                && draft
                    .payload
                    .get("relation-type")
                    .and_then(mneme_core::Value::as_symbol)
                    .map(mneme_core::Symbol::as_str)
                    == Some("ast_clone_of")
            {
                ast_clone_relations = ast_clone_relations.saturating_add(1);
                let props = draft
                    .payload
                    .get("properties")
                    .and_then(mneme_core::Value::as_dictionary);
                let status = props
                    .and_then(|map| map.get(&mneme_core::Value::symbol("status")))
                    .and_then(mneme_core::Value::as_symbol)
                    .map(mneme_core::Symbol::as_str);
                assert_eq!(status, Some("proposed"));
            } else if draft.kind == mneme_core::RecordKind::Proposal {
                proposals = proposals.saturating_add(1);
                assert_eq!(
                    draft
                        .payload
                        .get("status")
                        .and_then(mneme_core::Value::as_symbol)
                        .map(mneme_core::Symbol::as_str),
                    Some("proposed")
                );
            }
        }
        assert_eq!(ast_clone_relations, 2);
        assert_eq!(proposals, 2);
        Ok(())
    }

    #[test]
    fn oracle_seams_v1_parses_as_cargo_octet_verdicts() -> Result<(), String> {
        let payload = serde_json::json!({
            "schema_version": "octet-seams/v1",
            "files_scanned": 2,
            "rule_counts": { "vein/near-clone": 1 },
            "diagnostics": [
                {
                    "rule_id": "vein/near-clone",
                    "severity": "note",
                    "repo": "src",
                    "path": "vault.rs",
                    "start_line": 241,
                    "end_line": 244,
                    "symbol": "NoteIndex::note_tags",
                    "counterpart_repo": "src",
                    "counterpart_path": "vault.rs",
                    "counterpart_symbol": "NoteIndex::aliases",
                    "counterpart_start_line": 247,
                    "jaccard": 0.7872,
                    "message": "near clone found"
                }
            ]
        });
        let raw = serde_json::to_string(&payload).map_err(|e| e.to_string())?;

        let verdicts = parse_cargo_octet(&raw)?;
        assert_eq!(verdicts.len(), 2);
        assert_eq!(verdicts[0].verdict, "warning");
        assert_eq!(verdicts[0].summary, "cargo-octet: 1 finding(s)");
        assert_eq!(verdicts[1].verdict, "note");
        assert_eq!(verdicts[1].code.as_deref(), Some("vein/near-clone"));
        assert_eq!(verdicts[1].file.as_deref(), Some("vault.rs"));
        assert_eq!(verdicts[1].line, Some(241));
        assert_eq!(verdicts[1].summary, "vein/near-clone: near clone found");
        Ok(())
    }

    #[test]
    fn oracle_seams_v1_empty_diagnostics_passes_both_paths() -> Result<(), String> {
        let payload = serde_json::json!({
            "schema_version": "octet-seams/v1",
            "files_scanned": 5,
            "rule_counts": {},
            "diagnostics": []
        });
        let raw = serde_json::to_string(&payload).map_err(|e| e.to_string())?;

        assert_eq!(detect_format(&raw)?, InputFormat::Vein);
        let report = parse_vein_report(&raw)?;
        assert!(report.matches.is_empty());

        let verdicts = parse_cargo_octet(&raw)?;
        assert_eq!(verdicts.len(), 1);
        assert_eq!(verdicts[0].verdict, "passed");
        assert_eq!(verdicts[0].summary, "cargo-octet: 0 finding(s)");
        Ok(())
    }

    #[test]
    fn oracle_legacy_cargo_octet_findings_remain_supported() -> Result<(), String> {
        let payload = serde_json::json!({
            "metadata": { "tool_name": "cargo-octet" },
            "findings": [
                {
                    "lint": "raw_bool_parameter",
                    "severity": "warning",
                    "file": "src/lib.rs",
                    "line": 9,
                    "column": 3,
                    "message": "sample finding"
                }
            ]
        });
        let raw = serde_json::to_string(&payload).map_err(|e| e.to_string())?;

        assert_eq!(detect_format(&raw)?, InputFormat::CargoOctet);
        let verdicts = parse_cargo_octet(&raw)?;
        assert_eq!(verdicts.len(), 2);
        assert_eq!(verdicts[0].verdict, "warning");
        assert_eq!(verdicts[1].code.as_deref(), Some("raw_bool_parameter"));
        assert_eq!(verdicts[1].file.as_deref(), Some("src/lib.rs"));
        assert_eq!(verdicts[1].line, Some(9));
        assert_eq!(verdicts[1].column, Some(3));
        Ok(())
    }

    #[test]
    fn oracle_malformed_guard_batch_and_seams_fail_closed() {
        let missing_files = r#"{"schema":"octet.guard.batch.v1","files_scanned":1}"#;
        assert!(parse_cargo_octet(missing_files).is_err());

        let missing_diags = r#"{"schema_version":"octet-seams/v1","files_scanned":1}"#;
        assert!(parse_vein_report(missing_diags).is_err());
        assert!(parse_cargo_octet(missing_diags).is_err());
    }
}

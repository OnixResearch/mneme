//! Read-only adapters for `vein` clone JSON, `cargo test --message-format=json`,
//! `cargo-octet` JSON, and `just proofs` JSON receipts.
//!
//! Mined clones stay strictly `proposed` (`ast_clone_of` + `Proposal`), and
//! tool outputs are recorded as `oracle_verdict` `Episode` + `Entity` +
//! `Relation` observations without silently promoting any epistemic assertion.

use sha2::Digest as _;

/// Renders an optional line number into a record seed without allocating.
pub(crate) struct LineTag(pub(crate) Option<u64>);

impl std::fmt::Display for LineTag {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Some(line) => write!(formatter, "{line}"),
            None => Ok(()),
        }
    }
}

/// Input format selector for `mneme code ingest-oracle`.
///
/// The accepted oracle payload formats are a fixed,
/// reviewed set; every variant either parses through its own reader or is
/// deliberately empty at this stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
// Each admitted oracle format has its own verification route.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum InputFormat {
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
    #[serde(default = "String::new")]
    pub(crate) symbol: String,
    #[serde(default)]
    pub(crate) start_line: u64,
    #[serde(default)]
    pub(crate) end_line: u64,
    #[serde(default)]
    pub(crate) token_count: u64,
    #[serde(default = "String::new")]
    pub(crate) blake3: String,
}

/// One structural clone match from `vein --json`.
#[derive(Clone, Debug, serde::Deserialize)]
pub(crate) struct VeinCloneMatch {
    pub(crate) jaccard: f64,
    pub(crate) containment: f64,
    #[serde(default)]
    pub(crate) shared_shingles: u64,
    #[serde(default = "String::new")]
    pub(crate) exact_ast_match: String,
    pub(crate) left: VeinCodeUnitRef,
    pub(crate) right: VeinCodeUnitRef,
}

/// Top-level `vein --json` report.
#[derive(Clone, Debug, serde::Deserialize)]
pub(crate) struct VeinReport {
    #[serde(default = "Vec::new")]
    pub(crate) matches: Vec<VeinCloneMatch>,
    #[serde(default)]
    pub(crate) clusters: Vec<super::oracle_platonic::VeinSeamCluster>,
    #[serde(default)]
    pub(crate) structural_type_clusters: Vec<super::oracle_platonic::VeinStructuralTypeCluster>,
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
    pub(crate) artifact_digest: Option<String>,
    pub(crate) toolchain_digest: Option<String>,
    pub(crate) receipt: Option<mneme_core::ReproducibilityReceipt>,
}

impl ParsedVerdict {
    fn new(tool: &str, text: (String, String)) -> Self {
        let (verdict, summary) = text;
        Self {
            tool: tool.to_owned(),
            verdict,
            summary,
            file: None,
            line: None,
            column: None,
            byte_start: None,
            byte_end_exclusive: None,
            code: None,
            artifact_digest: None,
            toolchain_digest: None,
            receipt: None,
        }
    }

    fn at(mut self, location: VerdictLocation) -> Self {
        self.file = location.file;
        self.line = location.line;
        self.column = location.column;
        self.byte_start = location.byte_start;
        self.byte_end_exclusive = location.byte_end_exclusive;
        self
    }
}

/// Source location fields shared by parsed tool findings.
struct VerdictLocation {
    file: Option<String>,
    line: Option<u64>,
    column: Option<u64>,
    byte_start: Option<u64>,
    byte_end_exclusive: Option<u64>,
}

impl VerdictLocation {
    fn from_compiler_span(span: Option<&serde_json::Value>) -> Self {
        Self {
            file: span_string(span, "file_name"),
            line: span_u64(span, "line_start"),
            column: span_u64(span, "column_start"),
            byte_start: span_u64(span, "byte_start"),
            byte_end_exclusive: span_u64(span, "byte_end"),
        }
    }

    fn from_octet_finding(finding: &serde_json::Value) -> Self {
        Self {
            file: finding
                .get("file")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            line: finding.get("line").and_then(serde_json::Value::as_u64),
            column: finding.get("column").and_then(serde_json::Value::as_u64),
            byte_start: None,
            byte_end_exclusive: None,
        }
    }
}

fn span_string(span: Option<&serde_json::Value>, key: &str) -> Option<String> {
    span.and_then(|span| span.get(key))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
}

fn span_u64(span: Option<&serde_json::Value>, key: &str) -> Option<u64> {
    span.and_then(|span| span.get(key))
        .and_then(serde_json::Value::as_u64)
}

/// Detect the oracle format of `text` when `InputFormat::Auto` is requested.
pub(crate) fn detect_format(text: &str) -> Result<InputFormat, String> {
    let trimmed = strip_trailing_kernel_summary(text.trim());
    if trimmed.is_empty() {
        return Err("oracle input is empty".to_owned());
    }
    if let Some(format) = detect_json_format(trimmed) {
        return Ok(format);
    }
    detect_ndjson_format(trimmed)
        .ok_or_else(|| "could not auto-detect oracle JSON format".to_owned())
}

fn detect_json_format(text: &str) -> Option<InputFormat> {
    let value = serde_json::from_str::<serde_json::Value>(text).ok()?;
    detect_report_format(&value)
        .or_else(|| detect_receipt_format(&value))
        .or_else(|| detect_event_format(&value))
}

fn detect_report_format(value: &serde_json::Value) -> Option<InputFormat> {
    let has_vein_payload = value.get("matches").is_some()
        || value.get("clusters").is_some()
        || value.get("structural_type_clusters").is_some();
    if has_vein_payload && value.get("files_indexed").is_some() {
        return Some(InputFormat::Vein);
    }
    value
        .get("findings")
        .is_some()
        .then_some(InputFormat::CargoOctet)
}

fn detect_receipt_format(value: &serde_json::Value) -> Option<InputFormat> {
    if let Some(format) = value.get("format").and_then(serde_json::Value::as_str)
        && (format == mneme_core::KERNEL_PROOF_RECEIPT_V2_FORMAT
            || format == "mneme-kernel-proof-receipt")
    {
        return Some(InputFormat::JustProofs);
    }
    if let Some(tool) = value.get("tool").and_then(serde_json::Value::as_str)
        && (tool.contains("proofs") || tool.contains("kernel"))
    {
        return Some(InputFormat::JustProofs);
    }
    (value.get("theorems").is_some() || value.get("axioms_ok").is_some())
        .then_some(InputFormat::JustProofs)
}

fn detect_event_format(value: &serde_json::Value) -> Option<InputFormat> {
    (value.get("reason").is_some() || value.get("type").is_some()).then_some(InputFormat::CargoTest)
}

fn detect_ndjson_format(text: &str) -> Option<InputFormat> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(line)
            && (value.get("reason").is_some() || value.get("type").is_some())
        {
            return Some(InputFormat::CargoTest);
        }
    }
    None
}

/// Parse `vein --json` clone output.
pub(crate) fn parse_vein_report(text: &str) -> Result<VeinReport, String> {
    serde_json::from_str::<VeinReport>(text)
        .map_err(|error| format!("invalid vein clone JSON: {error}"))
}

/// Parse `cargo test --message-format=json` (NDJSON) or libtest JSON lines.
pub(crate) fn parse_cargo_test(text: &str) -> Result<Vec<ParsedVerdict>, String> {
    let mut verdicts = Vec::with_capacity(text.lines().count());
    for (idx, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        append_cargo_line(line, idx, &mut verdicts)?;
    }
    if verdicts.is_empty() {
        return Err("cargo test JSON contained no recognized verdict entries".to_owned());
    }
    Ok(verdicts)
}

fn append_cargo_line(
    line: &str,
    idx: usize,
    verdicts: &mut Vec<ParsedVerdict>,
) -> Result<(), String> {
    let value: serde_json::Value = serde_json::from_str(line).map_err(|error| {
        format!(
            "invalid cargo test JSON on line {}: {error}",
            idx.saturating_add(1)
        )
    })?;
    append_cargo_test_verdict(&value, verdicts);
    Ok(())
}

fn append_cargo_test_verdict(value: &serde_json::Value, verdicts: &mut Vec<ParsedVerdict>) {
    if let Some(reason) = value.get("reason").and_then(serde_json::Value::as_str) {
        match reason {
            "compiler-message" => {
                if let Some(verdict) = compiler_message_verdict(value) {
                    verdicts.push(verdict);
                }
            }
            "build-finished" => verdicts.push(build_finished_verdict(value)),
            _ => {}
        }
    } else if let Some(verdict) = libtest_event_verdict(value) {
        verdicts.push(verdict);
    }
}

fn compiler_message_verdict(value: &serde_json::Value) -> Option<ParsedVerdict> {
    let msg = value.get("message")?;
    let level = msg
        .get("level")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("note");
    let text_msg = msg
        .get("message")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let mut verdict = compiler_verdict_header((level, text_msg));
    verdict.code = compiler_message_code(msg);
    Some(
        verdict.at(VerdictLocation::from_compiler_span(primary_compiler_span(
            msg,
        ))),
    )
}

fn compiler_verdict_header(field: (&str, &str)) -> ParsedVerdict {
    let (level, text) = field;
    ParsedVerdict::new(
        "cargo-test",
        (verdict_for_level(level).to_owned(), text.to_owned()),
    )
}

fn compiler_message_code(msg: &serde_json::Value) -> Option<String> {
    msg.get("code")
        .and_then(|c| c.get("code"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
}

fn primary_compiler_span(msg: &serde_json::Value) -> Option<&serde_json::Value> {
    let spans = msg.get("spans").and_then(serde_json::Value::as_array)?;
    spans
        .iter()
        .find(|span| span.get("is_primary").and_then(serde_json::Value::as_bool) == Some(true))
        .or_else(|| spans.first())
}

fn build_finished_verdict(value: &serde_json::Value) -> ParsedVerdict {
    let is_success = value
        .get("success")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let (verdict, summary) = if is_success {
        ("passed", "cargo build-finished: success")
    } else {
        ("failed", "cargo build-finished: failed")
    };
    ParsedVerdict::new("cargo-test", (verdict.to_owned(), summary.to_owned()))
}

fn libtest_event_verdict(value: &serde_json::Value) -> Option<ParsedVerdict> {
    match value.get("type").and_then(serde_json::Value::as_str)? {
        "test" => libtest_test_verdict(value),
        "suite" => libtest_suite_verdict(value),
        _ => None,
    }
}

fn libtest_test_verdict(value: &serde_json::Value) -> Option<ParsedVerdict> {
    let event = json_str_or(value, ("event", ""));
    if !matches!(event, "ok" | "failed" | "ignored") {
        return None;
    }
    let name = json_str_or(value, ("name", "unknown"));
    let verdict = match event {
        "ok" => "passed",
        "failed" => "failed",
        _ => "skipped",
    };
    let mut parsed = ParsedVerdict::new(
        "cargo-test",
        (verdict.to_owned(), format!("test {name}: {event}")),
    );
    parsed.code = Some(name.to_owned());
    Some(parsed)
}

fn libtest_suite_verdict(value: &serde_json::Value) -> Option<ParsedVerdict> {
    let event = json_str_or(value, ("event", ""));
    if !matches!(event, "ok" | "failed") {
        return None;
    }
    let passed = json_u64_or(value, "passed");
    let failed = json_u64_or(value, "failed");
    Some(ParsedVerdict::new(
        "cargo-test",
        (
            if event == "ok" {
                "passed".to_owned()
            } else {
                "failed".to_owned()
            },
            format!("test suite {event}: passed={passed}, failed={failed}"),
        ),
    ))
}

fn json_str_or<'a>(value: &'a serde_json::Value, field: (&str, &'a str)) -> &'a str {
    let (key, default) = field;
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or(default)
}

fn json_u64_or(value: &serde_json::Value, key: &str) -> u64 {
    value
        .get(key)
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0)
}

fn verdict_for_level(level: &str) -> &str {
    if level == "error" { "failed" } else { level }
}

/// Parse `cargo-octet` JSON (`baseline` / `check --output-format json`).
pub(crate) fn parse_cargo_octet(text: &str) -> Result<Vec<ParsedVerdict>, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| format!("invalid cargo-octet JSON: {error}"))?;
    let findings = value
        .get("findings")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "cargo-octet JSON missing `findings` array".to_owned())?;

    let (mut verdicts, has_error) = parse_octet_findings(findings);
    let overall_verdict = octet_overall_verdict(findings, has_error);
    verdicts.insert(0, octet_summary_verdict(overall_verdict, findings.len()));
    Ok(verdicts)
}

fn parse_octet_findings(findings: &[serde_json::Value]) -> (Vec<ParsedVerdict>, bool) {
    let mut verdicts = Vec::with_capacity(findings.len().saturating_add(1));
    let mut has_error = false;
    for finding in findings {
        verdicts.push(octet_finding_verdict(finding, &mut has_error));
    }
    (verdicts, has_error)
}

fn octet_overall_verdict(findings: &[serde_json::Value], has_error: bool) -> &'static str {
    if findings.is_empty() {
        "passed"
    } else if has_error {
        "failed"
    } else {
        "warning"
    }
}

fn octet_finding_verdict(finding: &serde_json::Value, has_error: &mut bool) -> ParsedVerdict {
    let lint = json_str_or(finding, ("lint", "unknown"));
    let severity = json_str_or(finding, ("severity", "warning"));
    let is_error = severity == "error" || severity == "deny";
    if is_error {
        *has_error = true;
    }
    let message = json_str_or(finding, ("message", ""));
    let mut verdict = octet_verdict(severity, is_error, format!("{lint}: {message}"));
    verdict.code = Some(lint.to_owned());
    verdict.at(VerdictLocation::from_octet_finding(finding))
}

fn octet_verdict(severity: &str, is_error: bool, summary: String) -> ParsedVerdict {
    let verdict = if is_error { "failed" } else { severity };
    ParsedVerdict::new("cargo-octet", (verdict.to_owned(), summary))
}

fn octet_summary_verdict(overall_verdict: &str, finding_count: usize) -> ParsedVerdict {
    ParsedVerdict::new(
        "cargo-octet",
        (
            overall_verdict.to_owned(),
            format!("cargo-octet: {finding_count} finding(s)"),
        ),
    )
}

const MAX_PROOF_EXPORT_BYTES: usize = 8 * 1024 * 1024;
const ED25519_SIG_LEN: usize = 64;
const ED25519_SIG_HEX_LEN: usize = 128;
const KERNEL_RECEIPT_V2_VERSION: u64 = 2;
const KERNEL_RECEIPT_LABEL: &str = "mneme-kernel-proof-receipt-v2";

/// Process environment configuration for `just proofs` receipt verification.
///
/// The command shell captures this once; receipt parsing and signature checks
/// receive the captured values and never read process state themselves.
#[derive(Debug)]
pub(super) struct ProofEnvironment {
    source_root: Option<std::path::PathBuf>,
    trusted_signers: Option<String>,
}

impl ProofEnvironment {
    pub(super) fn capture(read: impl Fn(&'static str) -> Option<std::ffi::OsString>) -> Self {
        Self {
            source_root: read("MNEME_KERNEL_SOURCE_ROOT").map(std::path::PathBuf::from),
            trusted_signers: read("MNEME_TRUSTED_PROOF_SIGNERS")
                .and_then(|signers| signers.into_string().ok()),
        }
    }
}

/// Parse and cryptographically verify a `just proofs` JSON receipt.
///
/// Signed `mneme-kernel-proof-receipt/v2` receipts must pass Ed25519 signature
/// verification over canonical Preserves bytes, gzip/BLAKE3 proof-artifact
/// verification, and optional `MNEME_KERNEL_SOURCE_ROOT` BLAKE3 Merkle-root
/// binding before being admitted with verdict `verified`. Tampered v2 receipts
/// fail closed (`Err`), while unsigned/legacy JSON (including forged
/// `{"ok": true}`) is downgraded to `unverified-claim` and never admitted as
/// `verified` or `passed`.
pub(super) fn parse_just_proofs(
    text: &str,
    environment: &ProofEnvironment,
) -> Result<Vec<ParsedVerdict>, String> {
    let cleaned = strip_trailing_kernel_summary(text.trim());
    let value: serde_json::Value =
        serde_json::from_str(cleaned).map_err(|error| format!("invalid proofs JSON: {error}"))?;
    if value.get("format").and_then(serde_json::Value::as_str)
        == Some(mneme_core::KERNEL_PROOF_RECEIPT_V2_FORMAT)
    {
        let verified = verify_kernel_proof_receipt_v2(
            &value,
            environment.source_root.as_deref(),
            environment.trusted_signers.as_deref(),
        )?;
        return Ok(vec![verified]);
    }
    Ok(vec![legacy_proof_verdict(&value)?])
}

fn legacy_proof_verdict(value: &serde_json::Value) -> Result<ParsedVerdict, String> {
    let claimed = extract_legacy_proof_verdict(value)?;
    let downgraded = if claimed == "failed" {
        "failed".to_owned()
    } else {
        "unverified-claim".to_owned()
    };
    let raw_summary = value
        .get("summary")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("unsigned just proofs JSON");
    let summary = if downgraded == "unverified-claim" {
        format!("unverified-claim (unsigned receipt, claimed {claimed}): {raw_summary}")
    } else {
        format!("just proofs: failed ({raw_summary})")
    };
    Ok(ParsedVerdict::new("just-proofs", (downgraded, summary)))
}

fn strip_trailing_kernel_summary(text: &str) -> &str {
    if let Some(idx) = text.rfind("\nKERNEL-PROOFS:") {
        text[..idx].trim_end()
    } else {
        text
    }
}

fn extract_legacy_proof_verdict(value: &serde_json::Value) -> Result<String, String> {
    if let Some(v) = value.get("verdict").and_then(serde_json::Value::as_str) {
        Ok(v.to_owned())
    } else if let Some(ok) = value.get("ok").and_then(serde_json::Value::as_bool) {
        Ok(if ok { "passed" } else { "failed" }.to_owned())
    } else if let Some(status) = value.get("status").and_then(serde_json::Value::as_str) {
        Ok(status.to_owned())
    } else {
        Err("proofs JSON missing `verdict`, `ok`, or `status`".to_owned())
    }
}

fn verify_kernel_proof_receipt_v2(
    value: &serde_json::Value,
    source_root: Option<&std::path::Path>,
    trusted_signers: Option<&str>,
) -> Result<ParsedVerdict, String> {
    let receipt = parse_verified_receipt(value)?;
    verify_receipt_signature(value, &receipt, trusted_signers)?;
    if let Some(root) = source_root {
        verify_receipt_source_root(root, receipt.source_tree_blake3)?;
    }
    Ok(build_verified_verdict(&receipt))
}

/// A hex-encoded digest that a signed receipt binds.
#[derive(Clone, Copy)]
struct DigestHex<'a>(&'a str);

/// A hex-encoded Ed25519 signature.
#[derive(Clone, Copy)]
struct SigHex<'a>(&'a str);

/// Signed receipt fields that later phases re-check against the payload.
struct VerifiedReceipt<'a> {
    lean_version: &'a str,
    source_tree_blake3: &'a str,
    translation_sha256: &'a str,
    artifact_digest: &'a str,
    checker: &'a str,
    theorems: u64,
    kernel_functions: u64,
    constants: u64,
    replayed_theorems: u64,
}

fn parse_verified_receipt<'a>(value: &'a serde_json::Value) -> Result<VerifiedReceipt<'a>, String> {
    let header = parse_receipt_header(value)?;
    let artifact = parse_receipt_artifact(value)?;
    verify_artifact_matches(&artifact, &header)?;
    Ok(VerifiedReceipt {
        lean_version: header.lean_version,
        source_tree_blake3: header.source_tree_blake3,
        translation_sha256: header.translation_sha256,
        artifact_digest: artifact.artifact_digest,
        checker: artifact.checker,
        theorems: header.theorems,
        kernel_functions: header.kernel_functions,
        constants: artifact.constants,
        replayed_theorems: artifact.replayed_theorems,
    })
}

fn verify_artifact_matches(
    artifact: &ReceiptArtifact<'_>,
    header: &ReceiptHeader<'_>,
) -> Result<(), String> {
    verify_proof_artifact_export(
        artifact.compressed_b64,
        DigestHex(artifact.artifact_digest),
        ArtifactCounts {
            theorems: header.theorems,
            constants: artifact.constants,
        },
    )
}

struct ReceiptHeader<'a> {
    lean_version: &'a str,
    source_tree_blake3: &'a str,
    translation_sha256: &'a str,
    theorems: u64,
    kernel_functions: u64,
}

struct ReceiptArtifact<'a> {
    checker: &'a str,
    constants: u64,
    replayed_theorems: u64,
    artifact_digest: &'a str,
    compressed_b64: &'a str,
}

fn require_passed_v2(value: &serde_json::Value) -> Result<(), String> {
    let version = require_json_u64(value, "version")?;
    if version != KERNEL_RECEIPT_V2_VERSION {
        return Err(format!(
            "unsupported kernel proof receipt version {version}"
        ));
    }
    let verdict = require_json_str(value, "verdict")?;
    if verdict != "passed" {
        return Err(format!(
            "kernel proof receipt verdict is `{verdict}`, expected `passed`"
        ));
    }
    Ok(())
}

fn parse_receipt_header<'a>(value: &'a serde_json::Value) -> Result<ReceiptHeader<'a>, String> {
    require_passed_v2(value)?;
    let lean_version = require_json_str(value, "lean")?;
    let translation_sha256 = require_json_str(value, "translationSha256")?;
    let source_tree_blake3 = require_json_str(value, "sourceTreeBlake3")?;
    let _ = mneme_core::decode_hex_32(source_tree_blake3)?;
    let theorems = require_json_u64(value, "theorems")?;
    let kernel_functions = require_json_u64(value, "kernelFunctions")?;
    Ok(ReceiptHeader {
        lean_version,
        source_tree_blake3,
        translation_sha256,
        theorems,
        kernel_functions,
    })
}

fn parse_receipt_artifact<'a>(value: &'a serde_json::Value) -> Result<ReceiptArtifact<'a>, String> {
    let artifact = value
        .get("proofArtifact")
        .ok_or_else(|| "missing `proofArtifact` object".to_owned())?;
    let checker = require_json_str(artifact, "checker")?;
    let constants = require_json_u64(artifact, "constants")?;
    let replayed_theorems = require_json_u64(artifact, "replayedTheorems")?;
    let artifact_digest = require_json_str(artifact, "artifactDigestBlake3")?;
    let compressed_b64 = require_json_str(artifact, "compressedExportBase64")?;
    Ok(ReceiptArtifact {
        checker,
        constants,
        replayed_theorems,
        artifact_digest,
        compressed_b64,
    })
}

fn verify_receipt_signature(
    value: &serde_json::Value,
    receipt: &VerifiedReceipt<'_>,
    trusted_signers: Option<&str>,
) -> Result<(), String> {
    let sig_obj = value
        .get("signature")
        .ok_or_else(|| "missing `signature` object".to_owned())?;
    if require_json_str(sig_obj, "algorithm")? != "ed25519" {
        return Err("unsupported receipt signature algorithm".to_owned());
    }
    let pubkey_hex = require_json_str(sig_obj, "publicKeyHex")?;
    let sig_hex = require_json_str(sig_obj, "signatureHex")?;
    check_trusted_signer_allowlist(pubkey_hex, trusted_signers)?;

    let canonical_b64 = require_json_str(value, "canonicalPayloadBase64")?;
    let canonical_bytes = decode_base64_standard(canonical_b64)?;
    verify_ed25519_hex(&canonical_bytes, pubkey_hex, SigHex(sig_hex))?;
    verify_canonical_preserves_fields(&canonical_bytes, &canonical_expectation(receipt))
}

fn canonical_expectation<'a>(receipt: &VerifiedReceipt<'a>) -> CanonicalReceiptExpectation<'a> {
    CanonicalReceiptExpectation {
        source_tree_blake3: receipt.source_tree_blake3,
        translation_sha256: receipt.translation_sha256,
        artifact_digest: receipt.artifact_digest,
        checker: receipt.checker,
        theorems: receipt.theorems,
        kernel_functions: receipt.kernel_functions,
        constants: receipt.constants,
        replayed_theorems: receipt.replayed_theorems,
    }
}

fn verify_receipt_source_root(root: &std::path::Path, expected: &str) -> Result<(), String> {
    let actual_root = compute_kernel_source_tree_hex(root)?;
    if actual_root != expected {
        return Err(format!(
            "sourceTreeBlake3 mismatch: receipt binds {expected}, workspace tree is {actual_root}"
        ));
    }
    Ok(())
}

fn build_verified_verdict(receipt: &VerifiedReceipt<'_>) -> ParsedVerdict {
    let toolchain_digest = blake3_hex(receipt.lean_version.as_bytes());
    let reproducibility = verified_reproducibility(receipt, toolchain_digest.clone());
    let mut verdict = ParsedVerdict::new(
        "just-proofs",
        ("verified".to_owned(), verified_summary(receipt)),
    );
    verdict.code = Some("mneme-kernel-proof-receipt/v2".to_owned());
    verdict.artifact_digest = Some(receipt.source_tree_blake3.to_owned());
    verdict.toolchain_digest = Some(toolchain_digest);
    verdict.receipt = Some(reproducibility);
    verdict
}

fn verified_reproducibility(
    receipt: &VerifiedReceipt<'_>,
    toolchain_digest: String,
) -> mneme_core::ReproducibilityReceipt {
    let command_spec_digest = blake3_hex(b"node scripts/verify-kernel-proofs.mjs");
    mneme_core::ReproducibilityReceipt {
        subject_digest: receipt.source_tree_blake3.to_owned(),
        git_rev: "pinned-source-tree".to_owned(),
        flake_lock_digest: toolchain_digest,
        command_spec_digest,
        seed_class: "deterministic".to_owned(),
        boundary_conditions: verified_boundary_conditions(receipt.checker),
        outcome: "verified".to_owned(),
        metrics_digest: verified_metrics_digest(receipt),
    }
}

fn verified_metrics_digest(receipt: &VerifiedReceipt<'_>) -> String {
    blake3_hex(
        format!(
            "theorems={};functions={};constants={}",
            receipt.theorems, receipt.kernel_functions, receipt.constants
        )
        .as_bytes(),
    )
}

fn verified_boundary_conditions(checker: &str) -> Vec<String> {
    vec![
        format!("checker:{checker}"),
        "axioms:standard-only".to_owned(),
        "kernel:no-std".to_owned(),
    ]
}

fn verified_summary(receipt: &VerifiedReceipt<'_>) -> String {
    format!(
        "verified mneme-kernel-proof-receipt/v2 ({} theorems over {} kernel functions; {} constants replayed via {})",
        receipt.theorems, receipt.kernel_functions, receipt.constants, receipt.checker
    )
}

struct CanonicalReceiptExpectation<'a> {
    source_tree_blake3: &'a str,
    translation_sha256: &'a str,
    artifact_digest: &'a str,
    checker: &'a str,
    theorems: u64,
    kernel_functions: u64,
    constants: u64,
    replayed_theorems: u64,
}

fn verify_canonical_preserves_fields(
    canonical_bytes: &[u8],
    expected: &CanonicalReceiptExpectation<'_>,
) -> Result<(), String> {
    let decoded = mneme_core::binary::decode_canonical(canonical_bytes)
        .map_err(|diag| format!("non-canonical Preserves payload: {diag}"))?;
    let record = decoded
        .as_record()
        .ok_or_else(|| "canonical payload is not a Preserves record".to_owned())?;
    if record.label() != &mneme_core::Value::symbol(KERNEL_RECEIPT_LABEL)
        || record.fields().len() != 1
    {
        return Err("canonical payload has unexpected record label".to_owned());
    }
    let dict = record.fields()[0]
        .as_dictionary()
        .ok_or_else(|| "canonical payload body is not a dictionary".to_owned())?;
    canonical_fields_match(dict, expected)?;
    canonical_verdict_is_passed(dict)
}

fn canonical_str_field(
    dict: &std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    field: (&str, &str),
) -> Result<(), String> {
    let (key, want) = field;
    let actual = dict
        .get(&mneme_core::Value::symbol(key))
        .and_then(mneme_core::Value::as_string)
        .ok_or_else(|| format!("canonical payload missing string `{key}`"))?;
    if actual != want {
        return Err(format!("canonical payload `{key}` mismatch"));
    }
    Ok(())
}

fn canonical_u64_field(
    dict: &std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    field: (&str, u64),
) -> Result<(), String> {
    let (key, want) = field;
    let actual = dict
        .get(&mneme_core::Value::symbol(key))
        .and_then(mneme_core::Value::as_integer)
        .and_then(mneme_core::SignedInteger::to_i64)
        .and_then(|value| u64::try_from(value).ok())
        .ok_or_else(|| format!("canonical payload missing integer `{key}`"))?;
    if actual != want {
        return Err(format!("canonical payload `{key}` mismatch"));
    }
    Ok(())
}

fn canonical_fields_match(
    dict: &std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    expected: &CanonicalReceiptExpectation<'_>,
) -> Result<(), String> {
    canonical_str_field(dict, ("format", mneme_core::KERNEL_PROOF_RECEIPT_V2_FORMAT))?;
    canonical_str_field(dict, ("source-tree-blake3", expected.source_tree_blake3))?;
    canonical_str_field(dict, ("translation-sha256", expected.translation_sha256))?;
    canonical_str_field(dict, ("artifact-digest-blake3", expected.artifact_digest))?;
    canonical_str_field(dict, ("checker", expected.checker))?;
    canonical_u64_field(dict, ("version", KERNEL_RECEIPT_V2_VERSION))?;
    canonical_u64_field(dict, ("theorems", expected.theorems))?;
    canonical_u64_field(dict, ("kernel-functions", expected.kernel_functions))?;
    canonical_u64_field(dict, ("replayed-constants", expected.constants))?;
    canonical_u64_field(dict, ("replayed-theorems", expected.replayed_theorems))
}

fn canonical_verdict_is_passed(
    dict: &std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
) -> Result<(), String> {
    let verdict_sym = dict
        .get(&mneme_core::Value::symbol("verdict"))
        .and_then(mneme_core::Value::as_symbol)
        .map(mneme_core::Symbol::as_str);
    if verdict_sym != Some("passed") {
        return Err("canonical payload verdict is not `passed`".to_owned());
    }
    Ok(())
}

/// Artifact counts that a signed receipt binds.
struct ArtifactCounts {
    theorems: u64,
    constants: u64,
}

fn verify_proof_artifact_export(
    compressed_b64: &str,
    expected_digest: DigestHex<'_>,
    counts: ArtifactCounts,
) -> Result<(), String> {
    let raw = decode_proof_artifact(compressed_b64)?;
    let actual_digest = blake3_hex(&raw);
    if actual_digest != expected_digest.0 {
        return Err(format!(
            "proofArtifact BLAKE3 mismatch: expected {}, got {actual_digest}",
            expected_digest.0
        ));
    }
    let text = std::str::from_utf8(&raw)
        .map_err(|_| "proofArtifact export is not valid UTF-8".to_owned())?;
    let (theorem_count, has_matching_constants) = proof_artifact_counts(text, counts.constants);
    if theorem_count != counts.theorems || !has_matching_constants {
        return Err("proofArtifact export counts do not match signed receipt".to_owned());
    }
    Ok(())
}

fn decode_proof_artifact(compressed_b64: &str) -> Result<Vec<u8>, String> {
    let compressed = decode_base64_standard(compressed_b64)?;
    let mut decoder = flate2::read::GzDecoder::new(compressed.as_slice());
    let mut raw = Vec::new();
    let mut limited = std::io::Read::take(
        &mut decoder,
        (MAX_PROOF_EXPORT_BYTES as u64).saturating_add(1),
    );
    std::io::Read::read_to_end(&mut limited, &mut raw)
        .map_err(|error| format!("proofArtifact gunzip failed: {error}"))?;
    if raw.len() > MAX_PROOF_EXPORT_BYTES {
        return Err("proofArtifact exceeds maximum allowed size".to_owned());
    }
    Ok(raw)
}

fn proof_artifact_counts(text: &str, expected_constants: u64) -> (u64, bool) {
    let mut theorem_count = 0_u64;
    let mut has_matching_constants = false;
    for line in text.lines() {
        if line.starts_with("THEOREM ") {
            theorem_count = theorem_count.saturating_add(1);
        } else if let Some(rest) = line.strip_prefix("CONSTANTS ")
            && rest.trim().parse::<u64>().ok() == Some(expected_constants)
        {
            has_matching_constants = true;
        }
    }
    (theorem_count, has_matching_constants)
}

fn check_trusted_signer_allowlist(
    pubkey_hex: &str,
    trusted_signers: Option<&str>,
) -> Result<(), String> {
    let Some(raw) = trusted_signers else {
        return Ok(());
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    if signer_is_allowlisted((pubkey_hex, trimmed)) {
        return Ok(());
    }
    Err(format!(
        "receipt signer {pubkey_hex} is not in MNEME_TRUSTED_PROOF_SIGNERS"
    ))
}

fn signer_is_allowlisted(field: (&str, &str)) -> bool {
    let (pubkey_hex, allowlist) = field;
    let normalized = pubkey_hex.to_ascii_lowercase();
    allowlist
        .split(',')
        .map(str::trim)
        .any(|allowed| allowed.eq_ignore_ascii_case(&normalized))
}

/// Verify an Ed25519-signed [`mneme_core::SignedReceiptEnvelope`] (used for
/// both proof receipts and retention erasure compliance receipts) and decode
/// its canonical Preserves payload.
#[allow(dead_code)]
pub(crate) fn verify_signed_receipt_envelope(
    envelope: &mneme_core::SignedReceiptEnvelope,
) -> Result<mneme_core::Value, String> {
    let key = iroh::EndpointId::from_bytes(&envelope.public_key)
        .map_err(|_| "invalid Ed25519 public key in signed receipt envelope".to_owned())?;
    let sig = iroh::Signature::from_bytes(&envelope.signature);
    key.verify(&envelope.canonical_payload, &sig).map_err(|_| {
        "Ed25519 signature verification failed on signed receipt envelope".to_owned()
    })?;
    envelope.decode_payload()
}

/// Compute the BLAKE3 source-tree Merkle root over `crates/mneme-kernel/src/*.rs`,
/// `proofs/kernel/MnemeKernel.lean`, and `proofs/kernel/inventory.json`.
pub(crate) fn compute_kernel_source_tree_hex(root: &std::path::Path) -> Result<String, String> {
    let files = kernel_source_files(root)?;
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(path, bytes)| (path.as_ref(), bytes.as_slice()))
        .collect();
    let digest = mneme_core::compute_source_tree_merkle_root(&refs);
    Ok(mneme_core::encode_hex_bytes(&digest))
}

type KernelSourceFiles = Vec<(std::borrow::Cow<'static, str>, Vec<u8>)>;

fn kernel_source_files(root: &std::path::Path) -> Result<KernelSourceFiles, String> {
    let mut files = kernel_source_dir_files(root)?;
    append_kernel_evidence_files(root, &mut files)?;
    Ok(files)
}

fn kernel_source_dir_files(root: &std::path::Path) -> Result<KernelSourceFiles, String> {
    let src_dir = root.join("crates").join("mneme-kernel").join("src");
    let dir_entries = std::fs::read_dir(&src_dir)
        .map_err(|error| format!("read {}: {error}", src_dir.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("dir entry: {error}"))?;
    let mut files = Vec::with_capacity(dir_entries.len().saturating_add(2));
    for entry in dir_entries {
        push_kernel_source_file(&mut files, entry)?;
    }
    Ok(files)
}

fn push_kernel_source_file(
    files: &mut KernelSourceFiles,
    entry: std::fs::DirEntry,
) -> Result<(), String> {
    let name = entry.file_name();
    let Some(name_str) = name.to_str() else {
        return Ok(());
    };
    if !name_str.ends_with(".rs") {
        return Ok(());
    }
    let bytes = std::fs::read(entry.path())
        .map_err(|error| format!("read {}: {error}", entry.path().display()))?;
    files.push((
        std::borrow::Cow::Owned(format!("crates/mneme-kernel/src/{name_str}")),
        bytes,
    ));
    Ok(())
}

fn append_kernel_evidence_files(
    root: &std::path::Path,
    files: &mut KernelSourceFiles,
) -> Result<(), String> {
    for rel in [
        "proofs/kernel/MnemeKernel.lean",
        "proofs/kernel/inventory.json",
    ] {
        let full = root.join(rel);
        let bytes =
            std::fs::read(&full).map_err(|error| format!("read {}: {error}", full.display()))?;
        files.push((std::borrow::Cow::Borrowed(rel), bytes));
    }
    Ok(())
}

fn verify_ed25519_hex(payload: &[u8], pubkey_hex: &str, sig_hex: SigHex<'_>) -> Result<(), String> {
    let pubkey_bytes = mneme_core::decode_hex_32(pubkey_hex)?;
    let sig_bytes = decode_hex_64(sig_hex.0)?;
    let key = iroh::EndpointId::from_bytes(&pubkey_bytes)
        .map_err(|_| "invalid Ed25519 public key".to_owned())?;
    let sig = iroh::Signature::from_bytes(&sig_bytes);
    key.verify(payload, &sig)
        .map_err(|_| "Ed25519 signature verification failed".to_owned())
}

fn decode_hex_64(hex: &str) -> Result<[u8; ED25519_SIG_LEN], String> {
    if hex.len() != ED25519_SIG_HEX_LEN {
        return Err(format!(
            "expected {ED25519_SIG_HEX_LEN} hex characters for Ed25519 signature, got {}",
            hex.len()
        ));
    }
    let left = mneme_core::decode_hex_32(&hex[..ED25519_SIG_LEN])?;
    let right = mneme_core::decode_hex_32(&hex[ED25519_SIG_LEN..])?;
    let mut out = [0_u8; ED25519_SIG_LEN];
    out[..32].copy_from_slice(&left);
    out[32..].copy_from_slice(&right);
    Ok(out)
}

fn blake3_hex(bytes: &[u8]) -> String {
    let mut hasher =
        mneme_core::hashing::StreamingHasher::new(mneme_core::hashing::HashAlgorithm::Blake3);
    hasher.update(bytes);
    mneme_core::encode_hex_bytes(&hasher.finish())
}

fn decode_base64_standard(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !cleaned.len().is_multiple_of(4) {
        return Err("invalid base64 length".to_owned());
    }
    let mut out = Vec::with_capacity((cleaned.len() / 4).saturating_mul(3));
    for chunk in cleaned.as_chunks::<4>().0 {
        decode_base64_chunk(chunk, &mut out)?;
    }
    Ok(out)
}

fn decode_base64_chunk(chunk: &[u8; 4], out: &mut Vec<u8>) -> Result<(), String> {
    let a = base64_val(chunk[0])?;
    let b = base64_val(chunk[1])?;
    out.push((a << 2) | (b >> 4));
    if chunk[2] == b'=' {
        if chunk[3] != b'=' {
            return Err("invalid base64 padding".to_owned());
        }
        return Ok(());
    }
    let c = base64_val(chunk[2])?;
    out.push(((b & 0x0f) << 4) | (c >> 2));
    if chunk[3] != b'=' {
        let d = base64_val(chunk[3])?;
        out.push(((c & 0x03) << 6) | d);
    }
    Ok(())
}

fn base64_val(byte: u8) -> Result<u8, String> {
    match byte {
        b'A'..=b'Z' => Ok(byte.saturating_sub(b'A')),
        b'a'..=b'z' => Ok(byte.saturating_sub(b'a').saturating_add(26)),
        b'0'..=b'9' => Ok(byte.saturating_sub(b'0').saturating_add(52)),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err("invalid base64 character".to_owned()),
    }
}

fn require_json_str<'a>(obj: &'a serde_json::Value, key: &str) -> Result<&'a str, String> {
    obj.get(key)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("missing or non-string JSON field `{key}`"))
}

fn require_json_u64(obj: &serde_json::Value, key: &str) -> Result<u64, String> {
    obj.get(key)
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| format!("missing or non-integer JSON field `{key}`"))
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
    let existing_by_id = existing_vein_records(existing, scope);

    // Index existing code symbols by (repo, file, symbol_name/qname) so vein
    // clones attach to indexed code entities when already present.
    let indexed_symbols = index_vein_symbols(existing, scope);

    let mut drafts = Vec::with_capacity(report.matches.len().saturating_mul(2));
    let mut emitted_ids = std::collections::BTreeSet::new();
    let mut counters = VeinCounters::default();

    let ctx = VeinBuildCtx {
        existing_by_id: &existing_by_id,
        indexed_symbols: &indexed_symbols,
        scope,
        next_sequence,
    };

    for m in &report.matches {
        emit_vein_match(&ctx, m, &mut emitted_ids, &mut drafts, &mut counters);
    }

    let platonic = super::oracle_platonic::emit_platonic_clusters(
        &ctx,
        &report.clusters,
        &report.structural_type_clusters,
        &mut emitted_ids,
        &mut drafts,
    );

    (
        drafts,
        counters.stats(
            report.matches.len(),
            report.clusters.len(),
            report.structural_type_clusters.len(),
            platonic,
        ),
    )
}

fn existing_vein_records<'a>(
    existing: &'a [mneme_core::RecordEnvelope],
    scope: &mneme_core::ScopeId,
) -> std::collections::BTreeMap<mneme_core::RecordId, &'a mneme_core::RecordEnvelope> {
    existing
        .iter()
        .filter(|record| record.scope == *scope)
        .map(|record| (record.record_id, record))
        .collect()
}

#[derive(Default)]
struct VeinCounters {
    clone_relations: u64,
    proposals: u64,
}

impl VeinCounters {
    fn stats(
        self,
        matches_read: usize,
        seam_clusters_read: usize,
        type_shape_clusters_read: usize,
        platonic: super::oracle_platonic::PlatonicCounters,
    ) -> VeinImportStats {
        VeinImportStats {
            matches_read: matches_read as u64,
            clone_relations: self.clone_relations,
            proposals: self.proposals.saturating_add(platonic.proposals),
            seam_clusters_read: seam_clusters_read as u64,
            seam_clusters: platonic.seam_clusters,
            member_of_relations: platonic.member_of_relations,
            type_shape_clusters_read: type_shape_clusters_read as u64,
            type_shape_clusters: platonic.type_shape_clusters,
            type_units: platonic.type_units,
            isomorphic_type_shape_relations: platonic.isomorphic_type_shape_relations,
        }
    }
}

fn emit_vein_match(
    ctx: &VeinBuildCtx<'_>,
    m: &VeinCloneMatch,
    emitted_ids: &mut std::collections::BTreeSet<mneme_core::RecordId>,
    drafts: &mut Vec<mneme_store::RecordDraft>,
    counters: &mut VeinCounters,
) {
    let left_id = ensure_vein_unit(ctx, &m.left, emitted_ids, drafts);
    let right_id = ensure_vein_unit(ctx, &m.right, emitted_ids, drafts);
    let rel_id = det_record_id(&format!("code:rel:ast_clone_of:{left_id}:{right_id}"));
    if !ctx.existing_by_id.contains_key(&rel_id) && emitted_ids.insert(rel_id) {
        drafts.push(build_clone_relation_draft(
            ctx, m, left_id, right_id, rel_id,
        ));
        counters.clone_relations = counters.clone_relations.saturating_add(1);
    }
    let prop_id = det_record_id(&format!("code:proposal:ast_clone_of:{rel_id}"));
    if !ctx.existing_by_id.contains_key(&prop_id) && emitted_ids.insert(prop_id) {
        drafts.push(build_clone_proposal_draft(ctx, m, rel_id, prop_id));
        counters.proposals = counters.proposals.saturating_add(1);
    }
}

fn index_vein_symbols<'a>(
    existing: &'a [mneme_core::RecordEnvelope],
    scope: &mneme_core::ScopeId,
) -> std::collections::BTreeMap<(&'a str, &'a str, &'a str), mneme_core::RecordId> {
    existing
        .iter()
        .filter(|rec| rec.scope == *scope && rec.kind == mneme_core::RecordKind::Entity)
        .filter_map(vein_symbol_keys)
        .flat_map(vein_symbol_aliases)
        .flatten()
        .collect()
}

#[derive(Clone, Copy)]
struct VeinSymbolKeys<'a> {
    repo: &'a str,
    file: &'a str,
    name: Option<&'a str>,
    qname: Option<&'a str>,
    record_id: mneme_core::RecordId,
}

fn vein_symbol_keys(rec: &mneme_core::RecordEnvelope) -> Option<VeinSymbolKeys<'_>> {
    let props = payload_properties(rec)?;
    Some(VeinSymbolKeys {
        repo: property_string(props, "repo")?,
        file: property_string(props, "file")?,
        name: property_string(props, "name"),
        qname: property_string(props, "qualified-name"),
        record_id: rec.record_id,
    })
}

fn payload_properties(
    rec: &mneme_core::RecordEnvelope,
) -> Option<&std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>> {
    rec.payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
}

fn property_string<'a>(
    props: &'a std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    key: &str,
) -> Option<&'a str> {
    props
        .get(&mneme_core::Value::symbol(key))
        .and_then(mneme_core::Value::as_string)
}

type SymbolAlias<'a> = ((&'a str, &'a str, &'a str), mneme_core::RecordId);

fn vein_symbol_aliases(keys: VeinSymbolKeys<'_>) -> [Option<SymbolAlias<'_>>; 2] {
    [
        keys.name
            .map(|name| ((keys.repo, keys.file, name), keys.record_id)),
        keys.qname
            .map(|qname| ((keys.repo, keys.file, qname), keys.record_id)),
    ]
}

fn build_clone_relation_draft(
    ctx: &VeinBuildCtx<'_>,
    m: &VeinCloneMatch,
    left_id: mneme_core::RecordId,
    right_id: mneme_core::RecordId,
    rel_id: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    let payload = mneme_core::Payload::new([
        symbol_symbol(("relation-type", "ast_clone_of")),
        (mneme_core::Symbol::from("from"), local_entity_ref(left_id)),
        (mneme_core::Symbol::from("to"), local_entity_ref(right_id)),
        (
            mneme_core::Symbol::from("properties"),
            clone_relation_properties(m),
        ),
    ]);
    record_draft(
        ctx.scope,
        ctx.next_sequence,
        mneme_core::RecordKind::Relation,
        rel_id,
        payload,
    )
}

fn exact_match_label(m: &VeinCloneMatch) -> &str {
    if m.exact_ast_match.is_empty() {
        "near-clone"
    } else {
        m.exact_ast_match.as_str()
    }
}

fn clone_relation_properties(m: &VeinCloneMatch) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        symbol_string("containment", format!("{:.4}", m.containment)),
        symbol_symbol(("exact-ast-match", exact_match_label(m))),
        symbol_string("jaccard", format!("{:.4}", m.jaccard)),
        symbol_string("miner", "vein".to_owned()),
        symbol_string("shared-shingles", m.shared_shingles.to_string()),
        // Strictly proposed: mined clones are never silently promoted.
        symbol_symbol(("status", "proposed")),
    ])
}

pub(super) fn symbol_string(name: &str, value: String) -> (mneme_core::Symbol, mneme_core::Value) {
    (
        mneme_core::Symbol::from(name),
        mneme_core::Value::string(value),
    )
}

pub(super) fn symbol_symbol(field: (&str, &str)) -> (mneme_core::Symbol, mneme_core::Value) {
    let (name, value) = field;
    (
        mneme_core::Symbol::from(name),
        mneme_core::Value::symbol(value),
    )
}

pub(super) fn record_draft(
    scope: &mneme_core::ScopeId,
    next_sequence: u64,
    kind: mneme_core::RecordKind,
    record_id: mneme_core::RecordId,
    payload: mneme_core::Payload,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind,
        record_id,
        revision_id: det_revision_id(&format!("code:rev:{record_id}:seq:{next_sequence}")),
        predecessor: None,
        scope: scope.clone(),
        payload,
    }
}

fn build_clone_proposal_draft(
    ctx: &VeinBuildCtx<'_>,
    m: &VeinCloneMatch,
    rel_id: mneme_core::RecordId,
    prop_id: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    let payload = mneme_core::Payload::new([
        symbol_symbol(("proposal-kind", "ast_clone_of")),
        (
            mneme_core::Symbol::from("candidate"),
            local_relation_ref(rel_id),
        ),
        symbol_string("rationale", clone_rationale(m)),
        symbol_symbol(("status", "proposed")),
    ]);
    record_draft(
        ctx.scope,
        ctx.next_sequence,
        mneme_core::RecordKind::Proposal,
        prop_id,
        payload,
    )
}

fn clone_rationale(m: &VeinCloneMatch) -> String {
    format!(
        "vein AST clone candidate ({}/{}::{} <-> {}/{}::{}, jaccard={:.3}, containment={:.3})",
        m.left.repo,
        m.left.path,
        m.left.symbol,
        m.right.repo,
        m.right.path,
        m.right.symbol,
        m.jaccard,
        m.containment
    )
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct VeinImportStats {
    pub(crate) matches_read: u64,
    pub(crate) clone_relations: u64,
    pub(crate) proposals: u64,
    pub(crate) seam_clusters_read: u64,
    pub(crate) seam_clusters: u64,
    pub(crate) member_of_relations: u64,
    pub(crate) type_shape_clusters_read: u64,
    pub(crate) type_shape_clusters: u64,
    pub(crate) type_units: u64,
    pub(crate) isomorphic_type_shape_relations: u64,
}

pub(super) struct VeinBuildCtx<'a> {
    pub(super) existing_by_id:
        &'a std::collections::BTreeMap<mneme_core::RecordId, &'a mneme_core::RecordEnvelope>,
    pub(super) indexed_symbols:
        &'a std::collections::BTreeMap<(&'a str, &'a str, &'a str), mneme_core::RecordId>,
    pub(super) scope: &'a mneme_core::ScopeId,
    pub(super) next_sequence: u64,
}

pub(super) fn ensure_vein_repo(
    ctx: &VeinBuildCtx<'_>,
    repo_name: &str,
    emitted_ids: &mut std::collections::BTreeSet<mneme_core::RecordId>,
    drafts: &mut Vec<mneme_store::RecordDraft>,
) -> mneme_core::RecordId {
    let rid = det_record_id(&format!("code:repo:{repo_name}"));
    if !ctx.existing_by_id.contains_key(&rid) && emitted_ids.insert(rid) {
        drafts.push(vein_repo_draft(ctx, repo_name, rid));
    }
    rid
}

fn vein_repo_draft(
    ctx: &VeinBuildCtx<'_>,
    repo_name: &str,
    repo_id: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    let props = mneme_core::Value::symbol_dictionary([
        symbol_string("external-id", format!("code:repo:{repo_name}")),
        symbol_string("repo", repo_name.to_owned()),
    ]);
    let payload = mneme_core::Payload::new([
        symbol_symbol(("entity-type", "repo")),
        symbol_string("label", repo_name.to_owned()),
        (mneme_core::Symbol::from("properties"), props),
    ]);
    record_draft(
        ctx.scope,
        ctx.next_sequence,
        mneme_core::RecordKind::Entity,
        repo_id,
        payload,
    )
}

pub(super) fn ensure_vein_unit(
    ctx: &VeinBuildCtx<'_>,
    u: &VeinCodeUnitRef,
    emitted_ids: &mut std::collections::BTreeSet<mneme_core::RecordId>,
    drafts: &mut Vec<mneme_store::RecordDraft>,
) -> mneme_core::RecordId {
    let repo_id = ensure_vein_repo(ctx, &u.repo, emitted_ids, drafts);
    let unit_id = vein_unit_id(ctx, u);
    if !ctx.existing_by_id.contains_key(&unit_id) && emitted_ids.insert(unit_id) {
        drafts.push(build_vein_unit_draft(ctx, u, unit_id));
    }
    ensure_vein_unit_in_repo(ctx, unit_id, repo_id, emitted_ids, drafts);
    unit_id
}

fn vein_unit_id(ctx: &VeinBuildCtx<'_>, u: &VeinCodeUnitRef) -> mneme_core::RecordId {
    ctx.indexed_symbols
        .get(&(u.repo.as_str(), u.path.as_str(), u.symbol.as_str()))
        .copied()
        .unwrap_or_else(|| {
            det_record_id(&format!(
                "code:unit:{}:{}:{}:{}",
                u.repo, u.path, u.symbol, u.blake3
            ))
        })
}

fn build_vein_unit_draft(
    ctx: &VeinBuildCtx<'_>,
    u: &VeinCodeUnitRef,
    unit_id: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    let label = format!("{}/{}::{}", u.repo, u.path, u.symbol);
    let payload = mneme_core::Payload::new([
        symbol_symbol(("entity-type", "code_unit")),
        symbol_string("label", label),
        (
            mneme_core::Symbol::from("properties"),
            vein_unit_properties(u),
        ),
    ]);
    record_draft(
        ctx.scope,
        ctx.next_sequence,
        mneme_core::RecordKind::Entity,
        unit_id,
        payload,
    )
}

fn vein_unit_properties(u: &VeinCodeUnitRef) -> mneme_core::Value {
    let mut entries = vec![
        symbol_string("blake3", u.blake3.clone()),
        symbol_string("file", u.path.clone()),
        symbol_string("repo", u.repo.clone()),
        symbol_string("symbol", u.symbol.clone()),
    ];
    push_vein_optional_integer(&mut entries, "end-line", u.end_line);
    push_vein_optional_integer(&mut entries, "start-line", u.start_line);
    push_vein_optional_integer(&mut entries, "token-count", u.token_count);
    mneme_core::Value::symbol_dictionary(entries)
}

pub(super) fn push_vein_optional_integer(
    entries: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
    key: &str,
    value: u64,
) {
    if let Ok(value) = i64::try_from(value) {
        entries.push((
            mneme_core::Symbol::from(key),
            mneme_core::Value::integer(value),
        ));
    }
}

pub(super) fn ensure_vein_unit_in_repo(
    ctx: &VeinBuildCtx<'_>,
    unit_id: mneme_core::RecordId,
    repo_id: mneme_core::RecordId,
    emitted_ids: &mut std::collections::BTreeSet<mneme_core::RecordId>,
    drafts: &mut Vec<mneme_store::RecordDraft>,
) {
    let in_repo_id = det_record_id(&format!("code:rel:in_repo:{unit_id}:{repo_id}"));
    if !ctx.existing_by_id.contains_key(&in_repo_id) && emitted_ids.insert(in_repo_id) {
        drafts.push(record_draft(
            ctx.scope,
            ctx.next_sequence,
            mneme_core::RecordKind::Relation,
            in_repo_id,
            in_repo_payload(unit_id, repo_id),
        ));
    }
}

fn in_repo_payload(
    unit_id: mneme_core::RecordId,
    repo_id: mneme_core::RecordId,
) -> mneme_core::Payload {
    mneme_core::Payload::new([
        symbol_symbol(("relation-type", "in_repo")),
        (mneme_core::Symbol::from("from"), local_entity_ref(unit_id)),
        (mneme_core::Symbol::from("to"), local_entity_ref(repo_id)),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::symbol_dictionary([]),
        ),
    ])
}

/// Build `RecordDraft`s (`Episode` + `Entity` + optional `Relation`) for
/// `oracle_verdict` records.
pub(crate) struct VerdictContext<'a> {
    pub(crate) scope: &'a mneme_core::ScopeId,
    pub(crate) repo_name: Option<&'a str>,
    pub(crate) git_rev: Option<&'a str>,
    pub(crate) timestamp: mneme_core::Timestamp,
    pub(crate) next_sequence: u64,
}

pub(crate) fn build_verdict_drafts(
    verdicts: &[ParsedVerdict],
    existing: &[mneme_core::RecordEnvelope],
    ctx: &VerdictContext<'_>,
) -> (Vec<mneme_store::RecordDraft>, u64) {
    let mut existing_ids = existing_verdict_ids(existing, ctx);

    // Map (path -> (file_entity_id, source_pin)) for linking verdicts to files.
    let (file_entities, source_pins) = index_verdict_targets(existing, ctx);

    let mut drafts = Vec::with_capacity(verdicts.len().saturating_mul(3));
    let verdict_count = emit_verdicts(
        verdicts,
        ctx,
        &mut existing_ids,
        &mut drafts,
        VerdictTargets {
            file_entities,
            source_pins,
        },
    );
    (drafts, verdict_count)
}

fn emit_verdicts(
    verdicts: &[ParsedVerdict],
    ctx: &VerdictContext<'_>,
    existing_ids: &mut std::collections::BTreeSet<mneme_core::RecordId>,
    drafts: &mut Vec<mneme_store::RecordDraft>,
    targets: VerdictTargets<'_>,
) -> u64 {
    let mut state = VerdictDraftState {
        existing_ids,
        drafts,
        targets,
        count: 0,
    };
    for (idx, verdict) in verdicts.iter().enumerate() {
        state.emit(verdict, idx, ctx);
    }
    state.count
}

fn existing_verdict_ids(
    existing: &[mneme_core::RecordEnvelope],
    ctx: &VerdictContext<'_>,
) -> std::collections::BTreeSet<mneme_core::RecordId> {
    existing
        .iter()
        .filter(|record| record.scope == *ctx.scope)
        .map(|record| record.record_id)
        .collect()
}

struct VerdictTargets<'a> {
    file_entities: std::collections::BTreeMap<&'a str, mneme_core::RecordId>,
    source_pins: std::collections::BTreeMap<&'a str, mneme_core::SourcePin>,
}

struct VerdictDraftState<'a, 'e> {
    existing_ids: &'a mut std::collections::BTreeSet<mneme_core::RecordId>,
    drafts: &'a mut Vec<mneme_store::RecordDraft>,
    targets: VerdictTargets<'e>,
    count: u64,
}

impl VerdictDraftState<'_, '_> {
    fn emit(&mut self, v: &ParsedVerdict, idx: usize, ctx: &VerdictContext<'_>) {
        let (ep_id, ent_id) = verdict_ids(v, ctx, idx);
        if self.existing_ids.contains(&ep_id) || self.existing_ids.contains(&ent_id) {
            return;
        }
        self.existing_ids.insert(ep_id);
        self.existing_ids.insert(ent_id);
        let entries = build_episode_entries(v, ctx, &self.targets);
        self.drafts.push(build_episode_record(ctx, ep_id, entries));
        self.drafts
            .push(build_verdict_entity(v, ctx, ent_id, ep_id));
        self.push_relation(v, ctx, ent_id);
        self.count = self.count.saturating_add(1);
    }

    fn push_relation(
        &mut self,
        v: &ParsedVerdict,
        ctx: &VerdictContext<'_>,
        ent_id: mneme_core::RecordId,
    ) {
        if let Some(file) = v.file.as_deref()
            && let Some(&target_id) = self.targets.file_entities.get(file)
        {
            let rel_id = det_record_id(&format!("code:rel:oracle_verdict:{ent_id}:{target_id}"));
            if !self.existing_ids.contains(&rel_id) {
                self.existing_ids.insert(rel_id);
                self.drafts
                    .push(build_verdict_relation(v, ctx, ent_id, target_id, rel_id));
            }
        }
    }
}

fn build_episode_entries(
    v: &ParsedVerdict,
    ctx: &VerdictContext<'_>,
    targets: &VerdictTargets<'_>,
) -> Vec<(mneme_core::Symbol, mneme_core::Value)> {
    let mut entries = episode_base_entries(v, ctx);
    let linked_target = extend_episode_provenance(
        &mut entries,
        v,
        ctx,
        &targets.source_pins,
        &targets.file_entities,
    );
    let (typed_verdict, typed_receipt) = prepare_typed_verdict(v, ctx, linked_target);
    push_typed_verdict_entries(&mut entries, typed_verdict, typed_receipt);
    entries
}

fn push_typed_verdict_entries(
    entries: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
    typed_verdict: mneme_core::OracleVerdict,
    typed_receipt: Option<mneme_core::ReproducibilityReceipt>,
) {
    entries.push((
        mneme_core::Symbol::from("oracle-verdict"),
        typed_verdict.to_value(),
    ));
    if let Some(receipt) = typed_receipt {
        entries.push((
            mneme_core::Symbol::from("reproducibility-receipt"),
            receipt.to_value(),
        ));
    }
}

fn index_verdict_targets<'a>(
    existing: &'a [mneme_core::RecordEnvelope],
    ctx: &VerdictContext<'_>,
) -> (
    std::collections::BTreeMap<&'a str, mneme_core::RecordId>,
    std::collections::BTreeMap<&'a str, mneme_core::SourcePin>,
) {
    (
        file_entity_targets(existing, ctx),
        source_pin_targets(existing, ctx),
    )
}

fn file_entity_targets<'a>(
    existing: &'a [mneme_core::RecordEnvelope],
    ctx: &VerdictContext<'_>,
) -> std::collections::BTreeMap<&'a str, mneme_core::RecordId> {
    existing
        .iter()
        .filter(|rec| rec.scope == *ctx.scope)
        .filter(|rec| rec.kind == mneme_core::RecordKind::Entity)
        .filter(|rec| {
            rec.payload
                .get("entity-type")
                .and_then(mneme_core::Value::as_symbol)
                == Some(&mneme_core::Symbol::from("file"))
        })
        .filter_map(|rec| file_entity_path(rec, ctx).map(|path| (path, rec.record_id)))
        .collect()
}

fn file_entity_path<'a>(
    rec: &'a mneme_core::RecordEnvelope,
    ctx: &VerdictContext<'_>,
) -> Option<&'a str> {
    let props = rec
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)?;
    let is_repo_match = ctx.repo_name.is_none_or(|wanted| {
        props
            .get(&mneme_core::Value::symbol("repo"))
            .and_then(mneme_core::Value::as_string)
            == Some(wanted)
    });
    if !is_repo_match {
        return None;
    }
    props
        .get(&mneme_core::Value::symbol("path"))
        .and_then(mneme_core::Value::as_string)
}

fn source_pin_targets<'a>(
    existing: &'a [mneme_core::RecordEnvelope],
    ctx: &VerdictContext<'_>,
) -> std::collections::BTreeMap<&'a str, mneme_core::SourcePin> {
    existing
        .iter()
        .filter(|rec| rec.scope == *ctx.scope)
        .filter(|rec| rec.kind == mneme_core::RecordKind::SourceRevision)
        .filter_map(|rec| {
            let hint = rec
                .payload
                .get("path-hint")
                .and_then(mneme_core::Value::as_string)?;
            Some((
                hint,
                mneme_core::SourcePin::new(rec.record_id, rec.revision_id),
            ))
        })
        .flat_map(|(hint, pin)| source_pin_aliases(hint, ctx, pin))
        .collect()
}

fn source_pin_aliases<'a>(
    hint: &'a str,
    ctx: &VerdictContext<'_>,
    pin: mneme_core::SourcePin,
) -> [(&'a str, mneme_core::SourcePin); 2] {
    let rel_path = match ctx.repo_name {
        Some(repo) => hint.strip_prefix(&format!("{repo}/")).unwrap_or(hint),
        None => hint.split_once('/').map_or(hint, |(_, tail)| tail),
    };
    [(rel_path, pin), (hint, pin)]
}

fn verdict_ids(
    v: &ParsedVerdict,
    ctx: &VerdictContext<'_>,
    idx: usize,
) -> (mneme_core::RecordId, mneme_core::RecordId) {
    let rev_tag = ctx.git_rev.unwrap_or("unpinned");
    let file_tag = v.file.as_deref().unwrap_or("");
    let code_tag = v.code.as_deref().unwrap_or("");
    let seed = format!(
        "oracle:{}:{}:{rev_tag}:{file_tag}:{}:{code_tag}:{}:{idx}",
        v.tool,
        v.verdict,
        LineTag(v.line),
        v.summary
    );
    (
        det_record_id(&format!("ep:{seed}")),
        det_record_id(&format!("ent:{seed}")),
    )
}

fn episode_base_entries(
    v: &ParsedVerdict,
    ctx: &VerdictContext<'_>,
) -> Vec<(mneme_core::Symbol, mneme_core::Value)> {
    let occurred = mneme_core::ValidTime::instant(ctx.timestamp).to_value();
    vec![
        symbol_string("actor", v.tool.clone()),
        symbol_symbol(("episode-type", "oracle_verdict")),
        (mneme_core::Symbol::from("occurred"), occurred),
        symbol_string("summary", v.summary.clone()),
        symbol_symbol(("oracle-kind", &v.tool)),
        symbol_symbol(("verdict", &v.verdict)),
    ]
}

fn extend_episode_provenance(
    entries: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
    v: &ParsedVerdict,
    ctx: &VerdictContext<'_>,
    source_pins: &std::collections::BTreeMap<&str, mneme_core::SourcePin>,
    file_entities: &std::collections::BTreeMap<&str, mneme_core::RecordId>,
) -> Option<mneme_core::RecordId> {
    push_source_provenance(entries, v, ctx, source_pins);
    push_span_provenance(entries, v);
    push_linked_target(entries, v, file_entities)
}

fn push_source_provenance(
    entries: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
    v: &ParsedVerdict,
    ctx: &VerdictContext<'_>,
    source_pins: &std::collections::BTreeMap<&str, mneme_core::SourcePin>,
) {
    if let Some(pin) = v.file.as_deref().and_then(|f| source_pins.get(f)) {
        entries.push((mneme_core::Symbol::from("source"), pin.to_value()));
    }
    if let Some(rev) = ctx.git_rev {
        entries.push((
            mneme_core::Symbol::from("git-rev"),
            mneme_core::Value::string(rev.to_owned()),
        ));
    }
    if let Some(file) = &v.file {
        entries.push((
            mneme_core::Symbol::from("target-file"),
            mneme_core::Value::string(file.clone()),
        ));
    }
}

fn push_span_provenance(
    entries: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
    v: &ParsedVerdict,
) {
    if let (Some(start), Some(end_excl)) = (v.byte_start, v.byte_end_exclusive)
        && end_excl > start
        && let Ok(span) = mneme_core::SourceSpan::new(start, end_excl.saturating_sub(1))
    {
        entries.push((mneme_core::Symbol::from("span"), span.to_value()));
    }
}

fn push_linked_target(
    entries: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
    v: &ParsedVerdict,
    file_entities: &std::collections::BTreeMap<&str, mneme_core::RecordId>,
) -> Option<mneme_core::RecordId> {
    let linked_target = v
        .file
        .as_deref()
        .and_then(|f| file_entities.get(f))
        .copied();
    if let Some(target_id) = linked_target {
        entries.push((
            mneme_core::Symbol::from("target-entity"),
            local_entity_ref(target_id),
        ));
    }
    linked_target
}

fn prepare_typed_verdict(
    v: &ParsedVerdict,
    ctx: &VerdictContext<'_>,
    linked_target: Option<mneme_core::RecordId>,
) -> (
    mneme_core::OracleVerdict,
    Option<mneme_core::ReproducibilityReceipt>,
) {
    let typed_receipt = typed_verdict_receipt(v, ctx);
    let typed_verdict = mneme_core::OracleVerdict {
        tool: v.tool.clone(),
        target: verdict_target_label(v, linked_target),
        outcome: v.verdict.clone(),
        artifact_digest: v.artifact_digest.clone().unwrap_or_default(),
        toolchain_digest: v.toolchain_digest.clone().unwrap_or_default(),
        eval_rev: ctx.git_rev.unwrap_or("unpinned").to_owned(),
        receipt: typed_receipt.clone(),
    };
    (typed_verdict, typed_receipt)
}

fn typed_verdict_receipt(
    v: &ParsedVerdict,
    ctx: &VerdictContext<'_>,
) -> Option<mneme_core::ReproducibilityReceipt> {
    v.receipt.as_ref().map(|receipt| {
        let mut receipt = receipt.clone();
        if let Some(rev) = ctx.git_rev {
            receipt.git_rev = rev.to_owned();
        }
        receipt
    })
}

fn verdict_target_label(v: &ParsedVerdict, linked_target: Option<mneme_core::RecordId>) -> String {
    linked_target
        .map(|id| id.to_hex())
        .or_else(|| v.file.clone())
        .or_else(|| v.code.clone())
        .unwrap_or_else(|| v.tool.clone())
}

fn build_episode_record(
    ctx: &VerdictContext<'_>,
    ep_id: mneme_core::RecordId,
    entries: Vec<(mneme_core::Symbol, mneme_core::Value)>,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 2,
        kind: mneme_core::RecordKind::Episode,
        record_id: ep_id,
        revision_id: det_revision_id(&format!("code:rev:{ep_id}:seq:{}", ctx.next_sequence)),
        predecessor: None,
        scope: ctx.scope.clone(),
        payload: mneme_core::Payload::new(entries),
    }
}

fn verdict_entity_props(
    v: &ParsedVerdict,
    ctx: &VerdictContext<'_>,
    ep_id: mneme_core::RecordId,
) -> Vec<(mneme_core::Symbol, mneme_core::Value)> {
    let mut props = vec![
        symbol_string("episode-id", ep_id.to_hex()),
        symbol_symbol(("oracle-kind", &v.tool)),
        symbol_string("summary", v.summary.clone()),
        symbol_symbol(("verdict", &v.verdict)),
    ];
    push_optional_string(&mut props, "artifact-digest", v.artifact_digest.as_deref());
    push_optional_string(
        &mut props,
        "toolchain-digest",
        v.toolchain_digest.as_deref(),
    );
    if let Some(rev) = ctx.git_rev {
        props.push(symbol_string("git-rev", rev.to_owned()));
    }
    push_optional_string(&mut props, "file", v.file.as_deref());
    push_optional_integer(&mut props, "line", v.line);
    push_optional_integer(&mut props, "column", v.column);
    push_optional_string(&mut props, "code", v.code.as_deref());
    debug_assert!(
        props.len() >= 4,
        "episode properties always carry identity, kind, summary, and verdict"
    );
    debug_assert!(
        props
            .iter()
            .map(|(key, _)| key)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            == props.len(),
        "episode property keys are unique"
    );
    props
}

fn push_optional_string(
    props: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
    key: &str,
    value: Option<&str>,
) {
    if let Some(value) = value {
        props.push(symbol_string(key, value.to_owned()));
    }
}

fn push_optional_integer(
    props: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
    key: &str,
    value: Option<u64>,
) {
    if let Some(value) = value
        && let Ok(value) = i64::try_from(value)
    {
        props.push((
            mneme_core::Symbol::from(key),
            mneme_core::Value::integer(value),
        ));
    }
}

fn build_verdict_entity(
    v: &ParsedVerdict,
    ctx: &VerdictContext<'_>,
    ent_id: mneme_core::RecordId,
    ep_id: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    let props = verdict_entity_props(v, ctx, ep_id);
    let payload = mneme_core::Payload::new([
        symbol_symbol(("entity-type", "oracle_verdict")),
        symbol_string("label", verdict_entity_label(v)),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::symbol_dictionary(props),
        ),
    ]);
    record_draft(
        ctx.scope,
        ctx.next_sequence,
        mneme_core::RecordKind::Entity,
        ent_id,
        payload,
    )
}

fn verdict_entity_label(v: &ParsedVerdict) -> String {
    match &v.file {
        Some(file) => format!("{}: {} ({file})", v.tool, v.verdict),
        None => format!("{}: {}", v.tool, v.verdict),
    }
}

fn build_verdict_relation(
    v: &ParsedVerdict,
    ctx: &VerdictContext<'_>,
    ent_id: mneme_core::RecordId,
    target_id: mneme_core::RecordId,
    rel_id: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    record_draft(
        ctx.scope,
        ctx.next_sequence,
        mneme_core::RecordKind::Relation,
        rel_id,
        verdict_relation_payload(v, ent_id, target_id),
    )
}

fn verdict_relation_payload(
    v: &ParsedVerdict,
    ent_id: mneme_core::RecordId,
    target_id: mneme_core::RecordId,
) -> mneme_core::Payload {
    mneme_core::Payload::new([
        symbol_symbol(("relation-type", "oracle_verdict")),
        (mneme_core::Symbol::from("from"), local_entity_ref(ent_id)),
        (mneme_core::Symbol::from("to"), local_entity_ref(target_id)),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::symbol_dictionary([(
                mneme_core::Symbol::from("verdict"),
                mneme_core::Value::symbol(v.verdict.clone()),
            )]),
        ),
    ])
}

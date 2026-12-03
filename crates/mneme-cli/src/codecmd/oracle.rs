//! Read-only adapters for `vein` clone JSON, `cargo test --message-format=json`,
//! `cargo-octet` JSON, and `just proofs` JSON receipts.
//!
//! Mined clones stay strictly `proposed` (`ast_clone_of` + `Proposal`), and
//! tool outputs are recorded as `oracle_verdict` `Episode` + `Entity` +
//! `Relation` observations without silently promoting any epistemic assertion.

use std::collections::{BTreeMap, BTreeSet};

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
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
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

/// Detect the oracle format of `text` when `InputFormat::Auto` is requested.
pub(crate) fn detect_format(text: &str) -> Result<InputFormat, String> {
    let trimmed = strip_trailing_kernel_summary(text.trim());
    if trimmed.is_empty() {
        return Err("oracle input is empty".to_owned());
    }
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) {
        if value.get("matches").is_some() && value.get("files_indexed").is_some() {
            return Ok(InputFormat::Vein);
        }
        if value.get("findings").is_some()
            && value
                .get("metadata")
                .and_then(|m| m.get("tool_name"))
                .and_then(serde_json::Value::as_str)
                == Some("cargo-octet")
        {
            return Ok(InputFormat::CargoOctet);
        }
        if value.get("findings").is_some() {
            return Ok(InputFormat::CargoOctet);
        }
        if let Some(format) = value.get("format").and_then(serde_json::Value::as_str)
            && (format == mneme_core::KERNEL_PROOF_RECEIPT_V2_FORMAT
                || format == "mneme-kernel-proof-receipt")
        {
            return Ok(InputFormat::JustProofs);
        }
        if let Some(tool) = value.get("tool").and_then(serde_json::Value::as_str)
            && (tool.contains("proofs") || tool.contains("kernel"))
        {
            return Ok(InputFormat::JustProofs);
        }
        if value.get("theorems").is_some() || value.get("axioms_ok").is_some() {
            return Ok(InputFormat::JustProofs);
        }
        if value.get("reason").is_some() || value.get("type").is_some() {
            return Ok(InputFormat::CargoTest);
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
            return Ok(InputFormat::CargoTest);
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
    let mut verdicts = Vec::with_capacity(text.lines().count());
    for (idx, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let value: serde_json::Value = serde_json::from_str(line).map_err(|error| {
            format!(
                "invalid cargo test JSON on line {}: {error}",
                idx.saturating_add(1)
            )
        })?;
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
                        let verdict = verdict_for_level(level);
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
                            artifact_digest: None,
                            toolchain_digest: None,
                            receipt: None,
                        });
                    }
                }
                "build-finished" => {
                    let is_success = value
                        .get("success")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false);
                    verdicts.push(ParsedVerdict {
                        tool: "cargo-test".to_owned(),
                        verdict: if is_success {
                            "passed".to_owned()
                        } else {
                            "failed".to_owned()
                        },
                        summary: if is_success {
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
                        artifact_digest: None,
                        toolchain_digest: None,
                        receipt: None,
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
                    artifact_digest: None,
                    toolchain_digest: None,
                    receipt: None,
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
                    artifact_digest: None,
                    toolchain_digest: None,
                    receipt: None,
                });
            }
        }
    }
    if verdicts.is_empty() {
        return Err("cargo test JSON contained no recognized verdict entries".to_owned());
    }
    Ok(verdicts)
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

    let mut verdicts = Vec::with_capacity(findings.len().saturating_add(1));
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
            artifact_digest: None,
            toolchain_digest: None,
            receipt: None,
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
            artifact_digest: None,
            toolchain_digest: None,
            receipt: None,
        },
    );
    Ok(verdicts)
}

const MAX_PROOF_EXPORT_BYTES: usize = 8 * 1024 * 1024;
const ED25519_SIG_LEN: usize = 64;
const ED25519_SIG_HEX_LEN: usize = 128;
const KERNEL_RECEIPT_V2_VERSION: u64 = 2;
const KERNEL_RECEIPT_LABEL: &str = "mneme-kernel-proof-receipt-v2";

/// Parse and cryptographically verify a `just proofs` JSON receipt.
///
/// Signed `mneme-kernel-proof-receipt/v2` receipts must pass Ed25519 signature
/// verification over canonical Preserves bytes, gzip/BLAKE3 proof-artifact
/// verification, and optional `MNEME_KERNEL_SOURCE_ROOT` BLAKE3 Merkle-root
/// binding before being admitted with verdict `verified`. Tampered v2 receipts
/// fail closed (`Err`), while unsigned/legacy JSON (including forged
/// `{"ok": true}`) is downgraded to `unverified-claim` and never admitted as
/// `verified` or `passed`.
pub(crate) fn parse_just_proofs(text: &str) -> Result<Vec<ParsedVerdict>, String> {
    let source_root = std::env::var_os("MNEME_KERNEL_SOURCE_ROOT").map(std::path::PathBuf::from);
    parse_just_proofs_with_root(text, source_root.as_deref())
}

pub(crate) fn parse_just_proofs_with_root(
    text: &str,
    source_root: Option<&std::path::Path>,
) -> Result<Vec<ParsedVerdict>, String> {
    let cleaned = strip_trailing_kernel_summary(text.trim());
    let value: serde_json::Value =
        serde_json::from_str(cleaned).map_err(|error| format!("invalid proofs JSON: {error}"))?;
    if value.get("format").and_then(serde_json::Value::as_str)
        == Some(mneme_core::KERNEL_PROOF_RECEIPT_V2_FORMAT)
    {
        let verified = verify_kernel_proof_receipt_v2(&value, source_root)?;
        return Ok(vec![verified]);
    }

    let claimed = extract_legacy_proof_verdict(&value)?;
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
    Ok(vec![ParsedVerdict {
        tool: "just-proofs".to_owned(),
        verdict: downgraded,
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
    }])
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
) -> Result<ParsedVerdict, String> {
    let version = require_json_u64(value, "version")?;
    if version != KERNEL_RECEIPT_V2_VERSION {
        return Err(format!(
            "unsupported kernel proof receipt version {version}"
        ));
    }
    let verdict_str = require_json_str(value, "verdict")?;
    if verdict_str != "passed" {
        return Err(format!(
            "kernel proof receipt verdict is `{verdict_str}`, expected `passed`"
        ));
    }
    let lean_version = require_json_str(value, "lean")?;
    let translation_sha256 = require_json_str(value, "translationSha256")?;
    let source_tree_blake3 = require_json_str(value, "sourceTreeBlake3")?;
    let _ = mneme_core::decode_hex_32(source_tree_blake3)?;
    let theorems = require_json_u64(value, "theorems")?;
    let kernel_functions = require_json_u64(value, "kernelFunctions")?;

    let artifact = value
        .get("proofArtifact")
        .ok_or_else(|| "missing `proofArtifact` object".to_owned())?;
    let checker = require_json_str(artifact, "checker")?;
    let constants = require_json_u64(artifact, "constants")?;
    let replayed_theorems = require_json_u64(artifact, "replayedTheorems")?;
    let artifact_digest = require_json_str(artifact, "artifactDigestBlake3")?;
    let compressed_b64 = require_json_str(artifact, "compressedExportBase64")?;
    verify_proof_artifact_export(compressed_b64, artifact_digest, theorems, constants)?;

    let sig_obj = value
        .get("signature")
        .ok_or_else(|| "missing `signature` object".to_owned())?;
    if require_json_str(sig_obj, "algorithm")? != "ed25519" {
        return Err("unsupported receipt signature algorithm".to_owned());
    }
    let pubkey_hex = require_json_str(sig_obj, "publicKeyHex")?;
    let sig_hex = require_json_str(sig_obj, "signatureHex")?;
    check_trusted_signer_allowlist(pubkey_hex)?;

    let canonical_b64 = require_json_str(value, "canonicalPayloadBase64")?;
    let canonical_bytes = decode_base64_standard(canonical_b64)?;
    verify_ed25519_hex(&canonical_bytes, pubkey_hex, sig_hex)?;
    verify_canonical_preserves_fields(
        &canonical_bytes,
        &CanonicalReceiptExpectation {
            source_tree_blake3,
            translation_sha256,
            artifact_digest,
            checker,
            theorems,
            kernel_functions,
            constants,
            replayed_theorems,
        },
    )?;

    if let Some(root) = source_root {
        let actual_root = compute_kernel_source_tree_hex(root)?;
        if actual_root != source_tree_blake3 {
            return Err(format!(
                "sourceTreeBlake3 mismatch: receipt binds {source_tree_blake3}, workspace tree is {actual_root}"
            ));
        }
    }

    let toolchain_digest = blake3_hex(lean_version.as_bytes());
    let command_spec_digest = blake3_hex(b"node scripts/verify-kernel-proofs.mjs");
    let metrics_digest = blake3_hex(
        format!("theorems={theorems};functions={kernel_functions};constants={constants}")
            .as_bytes(),
    );
    let receipt = mneme_core::ReproducibilityReceipt {
        subject_digest: source_tree_blake3.to_owned(),
        git_rev: "pinned-source-tree".to_owned(),
        flake_lock_digest: toolchain_digest.clone(),
        command_spec_digest,
        seed_class: "deterministic".to_owned(),
        boundary_conditions: vec![
            format!("checker:{checker}"),
            "axioms:standard-only".to_owned(),
            "kernel:no-std".to_owned(),
        ],
        outcome: "verified".to_owned(),
        metrics_digest,
    };

    Ok(ParsedVerdict {
        tool: "just-proofs".to_owned(),
        verdict: "verified".to_owned(),
        summary: format!(
            "verified mneme-kernel-proof-receipt/v2 ({theorems} theorems over {kernel_functions} kernel functions; {constants} constants replayed via {checker})"
        ),
        file: None,
        line: None,
        column: None,
        byte_start: None,
        byte_end_exclusive: None,
        code: Some("mneme-kernel-proof-receipt/v2".to_owned()),
        artifact_digest: Some(source_tree_blake3.to_owned()),
        toolchain_digest: Some(toolchain_digest),
        receipt: Some(receipt),
    })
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
    let check_str = |key: &str, want: &str| -> Result<(), String> {
        let actual = dict
            .get(&mneme_core::Value::symbol(key))
            .and_then(mneme_core::Value::as_string)
            .ok_or_else(|| format!("canonical payload missing string `{key}`"))?;
        if actual != want {
            return Err(format!("canonical payload `{key}` mismatch"));
        }
        Ok(())
    };
    let check_u64 = |key: &str, want: u64| -> Result<(), String> {
        let actual = dict
            .get(&mneme_core::Value::symbol(key))
            .and_then(mneme_core::Value::as_integer)
            .and_then(mneme_core::SignedInteger::to_i64)
            .and_then(|v| u64::try_from(v).ok())
            .ok_or_else(|| format!("canonical payload missing integer `{key}`"))?;
        if actual != want {
            return Err(format!("canonical payload `{key}` mismatch"));
        }
        Ok(())
    };
    check_str("format", mneme_core::KERNEL_PROOF_RECEIPT_V2_FORMAT)?;
    check_str("source-tree-blake3", expected.source_tree_blake3)?;
    check_str("translation-sha256", expected.translation_sha256)?;
    check_str("artifact-digest-blake3", expected.artifact_digest)?;
    check_str("checker", expected.checker)?;
    check_u64("version", KERNEL_RECEIPT_V2_VERSION)?;
    check_u64("theorems", expected.theorems)?;
    check_u64("kernel-functions", expected.kernel_functions)?;
    check_u64("replayed-constants", expected.constants)?;
    check_u64("replayed-theorems", expected.replayed_theorems)?;
    let verdict_sym = dict
        .get(&mneme_core::Value::symbol("verdict"))
        .and_then(mneme_core::Value::as_symbol)
        .map(mneme_core::Symbol::as_str);
    if verdict_sym != Some("passed") {
        return Err("canonical payload verdict is not `passed`".to_owned());
    }
    Ok(())
}

fn verify_proof_artifact_export(
    compressed_b64: &str,
    expected_digest: &str,
    expected_theorems: u64,
    expected_constants: u64,
) -> Result<(), String> {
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
    let actual_digest = blake3_hex(&raw);
    if actual_digest != expected_digest {
        return Err(format!(
            "proofArtifact BLAKE3 mismatch: expected {expected_digest}, got {actual_digest}"
        ));
    }
    let text = std::str::from_utf8(&raw)
        .map_err(|_| "proofArtifact export is not valid UTF-8".to_owned())?;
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
    if theorem_count != expected_theorems || !has_matching_constants {
        return Err("proofArtifact export counts do not match signed receipt".to_owned());
    }
    Ok(())
}

fn check_trusted_signer_allowlist(pubkey_hex: &str) -> Result<(), String> {
    let Ok(raw) = std::env::var("MNEME_TRUSTED_PROOF_SIGNERS") else {
        return Ok(());
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let normalized = pubkey_hex.to_ascii_lowercase();
    let is_allowed = trimmed
        .split(',')
        .map(str::trim)
        .any(|allowed| allowed.eq_ignore_ascii_case(&normalized));
    if !is_allowed {
        return Err(format!(
            "receipt signer {pubkey_hex} is not in MNEME_TRUSTED_PROOF_SIGNERS"
        ));
    }
    Ok(())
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
    let src_dir = root.join("crates").join("mneme-kernel").join("src");
    let dir_entries = std::fs::read_dir(&src_dir)
        .map_err(|error| format!("read {}: {error}", src_dir.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("dir entry: {error}"))?;
    let mut files: Vec<(String, Vec<u8>)> = Vec::with_capacity(dir_entries.len().saturating_add(2));
    for entry in dir_entries {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !name_str.ends_with(".rs") {
            continue;
        }
        let bytes = std::fs::read(entry.path())
            .map_err(|error| format!("read {}: {error}", entry.path().display()))?;
        files.push((format!("crates/mneme-kernel/src/{name_str}"), bytes));
    }
    for rel in [
        "proofs/kernel/MnemeKernel.lean",
        "proofs/kernel/inventory.json",
    ] {
        let full = root.join(rel);
        let bytes =
            std::fs::read(&full).map_err(|error| format!("read {}: {error}", full.display()))?;
        files.push((rel.to_owned(), bytes));
    }
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(path, bytes)| (path.as_str(), bytes.as_slice()))
        .collect();
    let digest = mneme_core::compute_source_tree_merkle_root(&refs);
    Ok(mneme_core::encode_hex_bytes(&digest))
}

fn verify_ed25519_hex(payload: &[u8], pubkey_hex: &str, sig_hex: &str) -> Result<(), String> {
    let pubkey_bytes = mneme_core::decode_hex_32(pubkey_hex)?;
    let sig_bytes = decode_hex_64(sig_hex)?;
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
        let a = base64_val(chunk[0])?;
        let b = base64_val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = base64_val(chunk[2])?;
            out.push(((b & 0x0f) << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = base64_val(chunk[3])?;
                out.push(((c & 0x03) << 6) | d);
            }
        } else if chunk[3] != b'=' {
            return Err("invalid base64 padding".to_owned());
        }
    }
    Ok(out)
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

    let mut drafts = Vec::with_capacity(report.matches.len().saturating_mul(2));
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
            clone_relations = clone_relations.saturating_add(1);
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
            proposals = proposals.saturating_add(1);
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
pub(crate) fn build_verdict_drafts(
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
            let is_repo_match = repo_name.is_none_or(|wanted| {
                props
                    .get(&mneme_core::Value::symbol("repo"))
                    .and_then(mneme_core::Value::as_string)
                    == Some(wanted)
            });
            if is_repo_match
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

    let mut drafts = Vec::with_capacity(verdicts.len().saturating_mul(3));
    let mut verdict_count = 0_u64;

    for (idx, v) in verdicts.iter().enumerate() {
        let rev_tag = git_rev.unwrap_or("unpinned");
        let file_tag = v.file.as_deref().unwrap_or("");
        let code_tag = v.code.as_deref().unwrap_or("");
        let seed = format!(
            "oracle:{}:{}:{rev_tag}:{file_tag}:{}:{code_tag}:{}:{idx}",
            v.tool,
            v.verdict,
            LineTag(v.line),
            v.summary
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
            && let Ok(span) = mneme_core::SourceSpan::new(start, end_excl.saturating_sub(1))
        {
            ep_entries.push((mneme_core::Symbol::from("span"), span.to_value()));
        }
        let linked_target = v
            .file
            .as_deref()
            .and_then(|f| file_entities.get(f))
            .copied();
        if let Some(target_id) = linked_target {
            ep_entries.push((
                mneme_core::Symbol::from("target-entity"),
                local_entity_ref(target_id),
            ));
        }
        let typed_receipt = v.receipt.as_ref().map(|receipt| {
            let mut r = receipt.clone();
            if let Some(rev) = git_rev {
                r.git_rev = rev.to_owned();
            }
            r
        });
        let target_label = linked_target
            .map(|id| id.to_hex())
            .or_else(|| v.file.clone())
            .or_else(|| v.code.clone())
            .unwrap_or_else(|| v.tool.clone());
        let typed_verdict = mneme_core::OracleVerdict {
            tool: v.tool.clone(),
            target: target_label,
            outcome: v.verdict.clone(),
            artifact_digest: v.artifact_digest.clone().unwrap_or_default(),
            toolchain_digest: v.toolchain_digest.clone().unwrap_or_default(),
            eval_rev: rev_tag.to_owned(),
            receipt: typed_receipt.clone(),
        };
        ep_entries.push((
            mneme_core::Symbol::from("oracle-verdict"),
            typed_verdict.to_value(),
        ));
        if let Some(receipt) = typed_receipt {
            ep_entries.push((
                mneme_core::Symbol::from("reproducibility-receipt"),
                receipt.to_value(),
            ));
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
        if let Some(digest) = &v.artifact_digest {
            props.push((
                mneme_core::Symbol::from("artifact-digest"),
                mneme_core::Value::string(digest.clone()),
            ));
        }
        if let Some(tc) = &v.toolchain_digest {
            props.push((
                mneme_core::Symbol::from("toolchain-digest"),
                mneme_core::Value::string(tc.clone()),
            ));
        }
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
        verdict_count = verdict_count.saturating_add(1);
    }

    (drafts, verdict_count)
}

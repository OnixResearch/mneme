//! End-to-end tests for Proof-Carrying Code receipts (`mneme-kernel-proof-receipt/v2`),
//! forged unsigned `{"ok": true}` downgrade, signed erasure compliance envelopes,
//! Datalog `verdict/6` projection, and the checked-in Lakatosian research programme
//! rule bundle (`examples/research-programme-rules.json`).

const FIXED_CLOCK_NANOS: i64 = 1_700_000_000_000_000_000;
const SIGNER_SEED: u8 = 0x5a;
const OTHER_SIGNER_SEED: u8 = 0x99;
const MAX_TAMPER_REJECT_MILLIS: u128 = 2_000;

fn mneme_bin() -> &'static str {
    env!("CARGO_BIN_EXE_mneme")
}

fn fixed_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::FixedClock::new(
            mneme_core::Timestamp::from_nanos(FIXED_CLOCK_NANOS),
        )),
        Box::new(mneme_store::NoFaults),
    )
}

fn blake3_hex(bytes: &[u8]) -> String {
    let mut hasher =
        mneme_core::hashing::StreamingHasher::new(mneme_core::hashing::HashAlgorithm::Blake3);
    hasher.update(bytes);
    mneme_core::encode_hex_bytes(&hasher.finish())
}

fn six_bit_index(bits: u32) -> usize {
    usize::from(bits.to_le_bytes()[0] & 0x3f)
}

fn base64_digit(shifted: u32) -> char {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    char::from(TABLE[six_bit_index(shifted)])
}

fn base64_triple(chunk: &[u8]) -> u32 {
    let b0 = u32::from(chunk[0]);
    let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
    let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
    (b0 << 16) | (b1 << 8) | b2
}

fn push_base64_chunk(out: &mut String, chunk: &[u8]) {
    let triple = base64_triple(chunk);
    out.push(base64_digit(triple >> 18));
    out.push(base64_digit(triple >> 12));
    out.push(if chunk.len() > 1 {
        base64_digit(triple >> 6)
    } else {
        '='
    });
    out.push(if chunk.len() > 2 {
        base64_digit(triple)
    } else {
        '='
    });
}

fn encode_base64(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3).saturating_mul(4));
    for chunk in input.chunks(3) {
        push_base64_chunk(&mut out, chunk);
    }
    out
}

const KERNEL_FIXTURE_FILES: [(&str, &[u8]); 4] = [
    (
        "crates/mneme-kernel/src/lib.rs",
        b"#![no_std]\npub mod historytree;\n",
    ),
    (
        "crates/mneme-kernel/src/historytree.rs",
        b"pub fn verify_consistency_proof() -> bool { true }\n",
    ),
    (
        "proofs/kernel/MnemeKernel.lean",
        b"namespace mneme_kernel\nend mneme_kernel\n",
    ),
    (
        "proofs/kernel/inventory.json",
        br#"{"format":"mneme-kernel-proof-inventory","version":1,"theorems":[]}"#,
    ),
];

fn create_synthetic_kernel_tree(
    root: &std::path::Path,
) -> Result<String, Box<dyn std::error::Error>> {
    std::fs::create_dir_all(root.join("crates/mneme-kernel/src"))?;
    std::fs::create_dir_all(root.join("proofs/kernel"))?;
    for (relative, bytes) in KERNEL_FIXTURE_FILES {
        std::fs::write(root.join(relative), bytes)?;
    }
    let digest = mneme_core::compute_source_tree_merkle_root(&KERNEL_FIXTURE_FILES);
    Ok(mneme_core::encode_hex_bytes(&digest))
}

struct ProofArtifact {
    artifact_digest: String,
    compressed_b64: String,
}

fn build_proof_artifact(
    (constants, theorems): (u64, u64),
) -> Result<ProofArtifact, Box<dyn std::error::Error>> {
    let translation_sha256 = "11".repeat(32);
    let export_text = format!(
        "MNEME-KERNEL-REPLAY-EXPORT/v1\n\
         TRANSLATION_SHA256 {translation_sha256}\n\
         CONSTANTS {constants}\n\
         THEOREMS {theorems}\n\
         THEOREM mneme_kernel.history_tree.t1 thm 0 12345\n\
         THEOREM mneme_kernel.history_tree.t2 thm 0 67890\n"
    );
    let artifact_digest = blake3_hex(export_text.as_bytes());
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(6));
    std::io::Write::write_all(&mut encoder, export_text.as_bytes())?;
    let compressed = encoder.finish()?;
    Ok(ProofArtifact {
        artifact_digest,
        compressed_b64: encode_base64(&compressed),
    })
}

struct ReceiptFacts<'a> {
    source_tree_blake3: &'a str,
    translation_sha256: String,
    lean_version: &'a str,
    checker: &'a str,
    constants: u64,
    theorems: u64,
    kernel_functions: u64,
    artifact_digest: &'a str,
    axioms: Vec<String>,
}

fn canonical_receipt_value(facts: &ReceiptFacts<'_>) -> mneme_core::Value {
    mneme_core::Value::record_named(
        "mneme-kernel-proof-receipt-v2",
        vec![mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("artifact-digest-blake3"),
                mneme_core::Value::string(facts.artifact_digest),
            ),
            (
                mneme_core::Symbol::from("axioms"),
                mneme_core::Value::sequence(
                    facts
                        .axioms
                        .iter()
                        .map(|a| mneme_core::Value::string(a.clone()))
                        .collect(),
                ),
            ),
            (
                mneme_core::Symbol::from("checker"),
                mneme_core::Value::string(facts.checker),
            ),
            (
                mneme_core::Symbol::from("format"),
                mneme_core::Value::string(mneme_core::KERNEL_PROOF_RECEIPT_V2_FORMAT),
            ),
            (
                mneme_core::Symbol::from("kernel-functions"),
                mneme_core::Value::integer(facts.kernel_functions),
            ),
            (
                mneme_core::Symbol::from("lean"),
                mneme_core::Value::string(facts.lean_version),
            ),
            (
                mneme_core::Symbol::from("replayed-constants"),
                mneme_core::Value::integer(facts.constants),
            ),
            (
                mneme_core::Symbol::from("replayed-theorems"),
                mneme_core::Value::integer(facts.theorems),
            ),
            (
                mneme_core::Symbol::from("source-tree-blake3"),
                mneme_core::Value::string(facts.source_tree_blake3),
            ),
            (
                mneme_core::Symbol::from("theorems"),
                mneme_core::Value::integer(facts.theorems),
            ),
            (
                mneme_core::Symbol::from("translation-sha256"),
                mneme_core::Value::string(facts.translation_sha256.as_str()),
            ),
            (
                mneme_core::Symbol::from("verdict"),
                mneme_core::Value::symbol("passed"),
            ),
            (
                mneme_core::Symbol::from("version"),
                mneme_core::Value::integer(2_u64),
            ),
        ])],
    )
}

struct SignedReceiptMaterial {
    canonical_payload_base64: String,
    public_key_hex: String,
    signature_hex: String,
}

const FIXTURE_CONSTANTS: u64 = 42;
const FIXTURE_THEOREMS: u64 = 2;

fn receipt_facts<'a>(
    (source_tree_blake3, artifact_digest): (&'a str, &'a str),
) -> ReceiptFacts<'a> {
    ReceiptFacts {
        source_tree_blake3,
        translation_sha256: "11".repeat(32),
        lean_version: "Lean (version 4.35.0, x86_64-unknown-linux-gnu)",
        checker: "lean-kernel-replay",
        constants: FIXTURE_CONSTANTS,
        theorems: FIXTURE_THEOREMS,
        kernel_functions: 1,
        artifact_digest,
        axioms: vec![
            "Classical.choice".to_owned(),
            "Quot.sound".to_owned(),
            "propext".to_owned(),
        ],
    }
}

fn sign_canonical_payload(
    signing_key: &iroh::SecretKey,
    canonical_payload: &[u8],
) -> SignedReceiptMaterial {
    let signature = signing_key.sign(canonical_payload);
    SignedReceiptMaterial {
        canonical_payload_base64: encode_base64(canonical_payload),
        public_key_hex: mneme_core::encode_hex_bytes(signing_key.public().as_bytes()),
        signature_hex: mneme_core::encode_hex_bytes(&signature.to_bytes()),
    }
}

fn v2_receipt_json(
    facts: &ReceiptFacts<'_>,
    artifact: &ProofArtifact,
    signed: &SignedReceiptMaterial,
) -> serde_json::Value {
    serde_json::json!({
        "format": mneme_core::KERNEL_PROOF_RECEIPT_V2_FORMAT,
        "version": 2,
        "verdict": "passed",
        "lean": facts.lean_version,
        "translationSha256": &facts.translation_sha256,
        "sourceTreeBlake3": facts.source_tree_blake3,
        "theorems": facts.theorems,
        "kernelFunctions": facts.kernel_functions,
        "axioms": &facts.axioms,
        "proofArtifact": {
            "checker": facts.checker,
            "constants": facts.constants,
            "replayedTheorems": facts.theorems,
            "artifactDigestBlake3": &artifact.artifact_digest,
            "compressedExportBase64": &artifact.compressed_b64
        },
        "canonicalPayloadBase64": &signed.canonical_payload_base64,
        "signature": {
            "algorithm": "ed25519",
            "publicKeyHex": &signed.public_key_hex,
            "signatureHex": &signed.signature_hex,
            "keySource": "test"
        }
    })
}

fn build_signed_v2_receipt(
    source_tree_blake3: &str,
    signing_key: &iroh::SecretKey,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let artifact = build_proof_artifact((FIXTURE_CONSTANTS, FIXTURE_THEOREMS))?;
    let facts = receipt_facts((source_tree_blake3, artifact.artifact_digest.as_str()));
    let canonical_payload = mneme_core::binary::encode(&canonical_receipt_value(&facts));
    let signed = sign_canonical_payload(signing_key, &canonical_payload);
    Ok(v2_receipt_json(&facts, &artifact, &signed))
}

fn ingest_oracle_command(
    vault: &std::path::Path,
    (scope, git_rev): (&str, &str),
    envs: &[(&str, &str)],
) -> Result<std::process::Command, Box<dyn std::error::Error>> {
    let vault_str = vault.to_str().ok_or("non-utf8 vault path")?;
    let mut cmd = std::process::Command::new(mneme_bin());
    cmd.args(["code", "ingest-oracle", vault_str, "-", "--kind"])
        .args(["just-proofs", "--scope", scope, "--git-rev", git_rev])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    Ok(cmd)
}

fn run_ingest_oracle_stdin(
    vault: &std::path::Path,
    (scope, git_rev): (&str, &str),
    stdin_bytes: &[u8],
    envs: &[(&str, &str)],
) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    let mut cmd = ingest_oracle_command(vault, (scope, git_rev), envs)?;
    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        std::io::Write::write_all(&mut stdin, stdin_bytes)?;
    }
    Ok(child.wait_with_output()?)
}

#[test]
fn pcc_signed_receipt_v2_verifies_ingests_and_projects_to_verdict_6()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let vault = tmp.path().join("vault");
    let kernel_tree = tmp.path().join("mneme-core");
    let _ws = mneme_store::Workspace::create(&vault, fixed_config())?;

    let source_root_hex = create_synthetic_kernel_tree(&kernel_tree)?;
    let signing_key = iroh::SecretKey::from_bytes(&[SIGNER_SEED; 32]);
    let pubkey_hex = mneme_core::encode_hex_bytes(signing_key.public().as_bytes());
    let receipt_json = build_signed_v2_receipt(&source_root_hex, &signing_key)?;
    let payload = serde_json::to_vec_pretty(&receipt_json)?;

    let kernel_tree_str = kernel_tree.to_str().ok_or("non-utf8 kernel tree path")?;
    let out = run_ingest_oracle_stdin(
        &vault,
        ("project:pcc", "rev-verified-1"),
        &payload,
        &[
            ("MNEME_KERNEL_SOURCE_ROOT", kernel_tree_str),
            ("MNEME_TRUSTED_PROOF_SIGNERS", &pubkey_hex),
        ],
    )?;
    assert!(
        out.status.success(),
        "valid v2 receipt failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let mut ws = mneme_store::Workspace::open(&vault, fixed_config())?;
    let snap = ws.snapshot()?;
    let ep = snap
        .records
        .iter()
        .find(|r| r.kind == mneme_core::RecordKind::Episode)
        .ok_or("expected ingested oracle_verdict Episode")?;
    assert_eq!(
        ep.payload
            .get("verdict")
            .and_then(mneme_core::Value::as_symbol)
            .map(mneme_core::Symbol::as_str),
        Some("verified")
    );
    let typed_verdict = mneme_core::OracleVerdict::from_value(
        ep.payload
            .get("oracle-verdict")
            .ok_or("missing typed oracle-verdict")?,
    )?;
    assert_eq!(typed_verdict.outcome, "verified");
    assert_eq!(typed_verdict.artifact_digest, source_root_hex);
    assert_eq!(typed_verdict.eval_rev, "rev-verified-1");

    // Project into Datalog `verdict/6` and verify the exact 6-tuple.
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "pcc")?;
    let head = ws.current_revision()?;
    let bundle = mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "verdict-check".to_owned(),
        version: "1".to_owned(),
        schema_version: 3,
        base_predicates: std::collections::BTreeMap::from([("verdict".to_owned(), 6)]),
        complete_predicates: std::collections::BTreeSet::from(["verdict".to_owned()]),
        rules: Vec::new(),
    });
    let mut service = mneme_datalog::Service::new(&mut ws);
    let build = service.build(mneme_datalog::BuildRequest {
        actor: "pcc-test".to_owned(),
        scope: scope.clone(),
        revision: head,
        bundle,
        limits: mneme_datalog::Limits::default(),
        publish: false,
        incomplete_extents: std::collections::BTreeSet::new(),
        cancellation: None,
        access: mneme_memory::Access::scopes([scope]),
        at: None,
    })?;
    let rows = service.query_build(&build, mneme_datalog::Query::all("verdict", 16))?;
    assert_eq!(rows.rows.len(), 1);
    assert_eq!(
        rows.rows[0].values[2],
        mneme_core::Value::symbol("verified")
    );
    assert_eq!(
        rows.rows[0].values[3],
        mneme_core::Value::string(source_root_hex)
    );
    assert_eq!(
        rows.rows[0].values[5],
        mneme_core::Value::string("rev-verified-1")
    );
    Ok(())
}

#[test]
fn pcc_tampered_receipt_v2_and_source_tree_drift_fail_closed_fast()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let vault = tmp.path().join("vault");
    let kernel_tree = tmp.path().join("mneme-core");
    let _ws = mneme_store::Workspace::create(&vault, fixed_config())?;

    let source_root_hex = create_synthetic_kernel_tree(&kernel_tree)?;
    let signing_key = iroh::SecretKey::from_bytes(&[SIGNER_SEED; 32]);
    let other_key = iroh::SecretKey::from_bytes(&[OTHER_SIGNER_SEED; 32]);
    let other_pubkey_hex = mneme_core::encode_hex_bytes(other_key.public().as_bytes());
    let valid_json = build_signed_v2_receipt(&source_root_hex, &signing_key)?;
    let kernel_tree_str = kernel_tree.to_str().ok_or("non-utf8 kernel tree path")?;

    // 1. 1-byte tamper in compressed proofArtifact must fail closed in < 2s.
    let mut bad_artifact = valid_json.clone();
    let orig_b64 = bad_artifact["proofArtifact"]["compressedExportBase64"]
        .as_str()
        .ok_or("missing b64")?
        .to_owned();
    let mut b64_bytes = orig_b64.into_bytes();
    let mid = b64_bytes.len() / 2;
    b64_bytes[mid] = if b64_bytes[mid] == b'A' { b'B' } else { b'A' };
    bad_artifact["proofArtifact"]["compressedExportBase64"] =
        serde_json::Value::String(String::from_utf8(b64_bytes)?);
    let t0 = std::time::Instant::now();
    let out_art = run_ingest_oracle_stdin(
        &vault,
        ("project:pcc", "rev-tamper-1"),
        &serde_json::to_vec(&bad_artifact)?,
        &[("MNEME_KERNEL_SOURCE_ROOT", kernel_tree_str)],
    )?;
    assert!(!out_art.status.success());
    assert!(t0.elapsed().as_millis() < MAX_TAMPER_REJECT_MILLIS);

    // 2. 1-byte tamper in Ed25519 signature must fail closed.
    let mut bad_sig = valid_json.clone();
    let orig_sig = bad_sig["signature"]["signatureHex"]
        .as_str()
        .ok_or("missing sig")?
        .to_owned();
    let mut sig_chars = orig_sig.into_bytes();
    sig_chars[0] = if sig_chars[0] == b'0' { b'1' } else { b'0' };
    bad_sig["signature"]["signatureHex"] = serde_json::Value::String(String::from_utf8(sig_chars)?);
    let out_sig = run_ingest_oracle_stdin(
        &vault,
        ("project:pcc", "rev-tamper-2"),
        &serde_json::to_vec(&bad_sig)?,
        &[("MNEME_KERNEL_SOURCE_ROOT", kernel_tree_str)],
    )?;
    assert!(!out_sig.status.success());

    // 3. Untrusted signer when MNEME_TRUSTED_PROOF_SIGNERS pins another key must fail closed.
    let out_untrusted = run_ingest_oracle_stdin(
        &vault,
        ("project:pcc", "rev-tamper-3"),
        &serde_json::to_vec(&valid_json)?,
        &[
            ("MNEME_KERNEL_SOURCE_ROOT", kernel_tree_str),
            ("MNEME_TRUSTED_PROOF_SIGNERS", &other_pubkey_hex),
        ],
    )?;
    assert!(!out_untrusted.status.success());

    // 4. Modifying 1 byte of kernel Rust source breaks sourceTreeBlake3 binding.
    std::fs::write(
        kernel_tree
            .join("crates")
            .join("mneme-kernel")
            .join("src")
            .join("historytree.rs"),
        b"pub fn verify_consistency_proof() -> bool { false }\n",
    )?;
    let out_drift = run_ingest_oracle_stdin(
        &vault,
        ("project:pcc", "rev-tamper-4"),
        &serde_json::to_vec(&valid_json)?,
        &[("MNEME_KERNEL_SOURCE_ROOT", kernel_tree_str)],
    )?;
    assert!(!out_drift.status.success());
    Ok(())
}

#[test]
fn unsigned_forged_ok_true_json_downgrades_to_unverified_claim()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let vault = tmp.path().join("vault");
    let _ws = mneme_store::Workspace::create(&vault, fixed_config())?;

    let forged = br#"{"ok": true}"#;
    let out = run_ingest_oracle_stdin(&vault, ("project:pcc", "rev-forged"), forged, &[])?;
    assert!(
        out.status.success(),
        "forged unsigned JSON should downgrade cleanly: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let ws = mneme_store::Workspace::open(&vault, fixed_config())?;
    let snap = ws.snapshot()?;
    let ep = snap
        .records
        .iter()
        .find(|r| r.kind == mneme_core::RecordKind::Episode)
        .ok_or("expected downgraded oracle_verdict Episode")?;
    let verdict_sym = ep
        .payload
        .get("verdict")
        .and_then(mneme_core::Value::as_symbol)
        .map(mneme_core::Symbol::as_str);
    assert_eq!(verdict_sym, Some("unverified-claim"));
    assert_ne!(verdict_sym, Some("verified"));
    assert_ne!(verdict_sym, Some("passed"));
    Ok(())
}

#[test]
fn signed_erasure_compliance_receipt_envelope_verifies_and_rejects_tamper()
-> Result<(), Box<dyn std::error::Error>> {
    let signing_key = iroh::SecretKey::from_bytes(&[SIGNER_SEED; 32]);
    let erasure = mneme_core::ErasureComplianceReceipt {
        operation_id: "erasure-2026-11-26".to_owned(),
        eligibility_generation: 9,
        erased_count: 14,
        manifest_digest: "ab".repeat(32),
        workspace_revision: "cd".repeat(16),
    };
    let canonical_payload = erasure.canonical_bytes();
    let signature = signing_key.sign(&canonical_payload);
    let envelope = mneme_core::SignedReceiptEnvelope {
        schema: mneme_core::ERASURE_COMPLIANCE_RECEIPT_FORMAT.to_owned(),
        canonical_payload,
        public_key: *signing_key.public().as_bytes(),
        signature: signature.to_bytes(),
    };

    let wire = mneme_core::binary::encode(&envelope.to_value());
    let decoded_val = mneme_core::binary::decode_canonical(&wire)?;
    let decoded_env = mneme_core::SignedReceiptEnvelope::from_value(&decoded_val)?;
    let key = iroh::EndpointId::from_bytes(&decoded_env.public_key)?;
    let sig = iroh::Signature::from_bytes(&decoded_env.signature);
    key.verify(&decoded_env.canonical_payload, &sig)?;
    let decoded_erasure =
        mneme_core::ErasureComplianceReceipt::from_value(&decoded_env.decode_payload()?)?;
    assert_eq!(decoded_erasure, erasure);

    // 1-byte tamper of canonical_payload breaks Ed25519 verification.
    let mut tampered = decoded_env;
    if let Some(first) = tampered.canonical_payload.first_mut() {
        *first ^= 0x01;
    }
    assert!(key.verify(&tampered.canonical_payload, &sig).is_err());
    Ok(())
}

fn entity_draft(
    id_byte: u8,
    (kind, label): (&str, &str),
    scope: &mneme_core::ScopeId,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: mneme_core::RecordId::from_bytes([id_byte; 16]),
        revision_id: mneme_core::RevisionId::from_bytes([id_byte.wrapping_add(0x40); 16]),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol(kind),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(label),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary([]),
            ),
        ]),
    }
}

fn local_entity_ref(record: mneme_core::RecordId) -> mneme_core::Value {
    mneme_core::Value::record_named(
        "local-ref",
        vec![record.to_value(), mneme_core::Value::symbol("entity")],
    )
}

fn relation_draft(
    id_byte: u8,
    rel_type: &str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id: mneme_core::RecordId::from_bytes([id_byte; 16]),
        revision_id: mneme_core::RevisionId::from_bytes([id_byte.wrapping_add(0x60); 16]),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("relation-type"),
                mneme_core::Value::symbol(rel_type),
            ),
            (mneme_core::Symbol::from("from"), local_entity_ref(from)),
            (mneme_core::Symbol::from("to"), local_entity_ref(to)),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary([]),
            ),
        ]),
    }
}

fn fixed_occurred_value() -> mneme_core::Value {
    mneme_core::ValidTime::instant(mneme_core::Timestamp::from_nanos(FIXED_CLOCK_NANOS)).to_value()
}

fn verdict_episode_draft(
    id_byte: u8,
    target: mneme_core::RecordId,
    verdict: &mneme_core::OracleVerdict,
    scope: &mneme_core::ScopeId,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 2,
        kind: mneme_core::RecordKind::Episode,
        record_id: mneme_core::RecordId::from_bytes([id_byte; 16]),
        revision_id: mneme_core::RevisionId::from_bytes([id_byte.wrapping_add(0x80); 16]),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("actor"),
                mneme_core::Value::string(verdict.tool.clone()),
            ),
            (
                mneme_core::Symbol::from("episode-type"),
                mneme_core::Value::symbol("oracle_verdict"),
            ),
            (mneme_core::Symbol::from("occurred"), fixed_occurred_value()),
            (
                mneme_core::Symbol::from("summary"),
                mneme_core::Value::string(format!("{}: {}", verdict.tool, verdict.outcome)),
            ),
            (
                mneme_core::Symbol::from("oracle-kind"),
                mneme_core::Value::symbol(verdict.tool.clone()),
            ),
            (
                mneme_core::Symbol::from("verdict"),
                mneme_core::Value::symbol(verdict.outcome.clone()),
            ),
            (
                mneme_core::Symbol::from("target-entity"),
                local_entity_ref(target),
            ),
            (
                mneme_core::Symbol::from("oracle-verdict"),
                verdict.to_value(),
            ),
        ]),
    }
}

#[test]
fn lakatosian_research_programme_bundle_derives_staleness_and_problemshifts()
-> Result<(), Box<dyn std::error::Error>> {
    let rules_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples")
        .join("research-programme-rules.json");
    let raw_json = std::fs::read_to_string(&rules_path)?;
    let bundle_val = mneme_core::transport::decode_document(&raw_json)?;
    let bundle = mneme_api::parse_bundle(&bundle_val, &mneme_core::Path::root())
        .map_err(|err| format!("parse research-programme-rules.json failed: {err:?}"))?;
    assert_eq!(bundle.id, "mneme.research-programme");

    let tmp = tempfile::tempdir()?;
    let sc = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "lakatos")?;
    let mut ws = mneme_store::Workspace::create(tmp.path(), fixed_config())?;

    let prog = mneme_core::RecordId::from_bytes([0x01; 16]);
    let rev1 = mneme_core::RecordId::from_bytes([0x02; 16]);
    let rev2 = mneme_core::RecordId::from_bytes([0x03; 16]);
    let rev3 = mneme_core::RecordId::from_bytes([0x04; 16]);
    let rev4 = mneme_core::RecordId::from_bytes([0x05; 16]);
    let hard_inv = mneme_core::RecordId::from_bytes([0x06; 16]);
    let case1 = mneme_core::RecordId::from_bytes([0x07; 16]);
    let case2 = mneme_core::RecordId::from_bytes([0x08; 16]);
    let bound1 = mneme_core::RecordId::from_bytes([0x09; 16]);
    let waiver1 = mneme_core::RecordId::from_bytes([0x0a; 16]);
    let head_digest_ent = mneme_core::RecordId::from_bytes([0x0b; 16]);

    let old_digest = "aa".repeat(32);
    let drifted_digest = "ff".repeat(32);
    let tc_digest = "bb".repeat(32);

    let make_ov = |target: &str, outcome: &str, rev: &str| mneme_core::OracleVerdict {
        tool: "just-proofs".to_owned(),
        target: target.to_owned(),
        outcome: outcome.to_owned(),
        artifact_digest: old_digest.clone(),
        toolchain_digest: tc_digest.clone(),
        eval_rev: rev.to_owned(),
        receipt: None,
    };

    let records = vec![
        entity_draft(0x01, ("research_programme", "mneme-kernel-programme"), &sc),
        entity_draft(0x02, ("revision", "rev-1"), &sc),
        entity_draft(0x03, ("revision", "rev-2"), &sc),
        entity_draft(0x04, ("revision", "rev-3"), &sc),
        entity_draft(0x05, ("revision", "rev-4"), &sc),
        entity_draft(0x06, ("invariant", "append-only-history"), &sc),
        entity_draft(0x07, ("case", "consistency-proof-base"), &sc),
        entity_draft(0x08, ("case", "consistency-proof-100k"), &sc),
        entity_draft(0x09, ("boundary", "no-std-zero-alloc"), &sc),
        entity_draft(0x0a, ("waiver", "temporary-lint-waiver"), &sc),
        entity_draft(0x0b, ("digest", drifted_digest.as_str()), &sc),
        // Programme membership & step edges: rev1 -> rev2 -> rev3 -> rev4
        relation_draft(0x10, "in_programme", rev1, prog, &sc),
        relation_draft(0x11, "in_programme", rev2, prog, &sc),
        relation_draft(0x12, "in_programme", rev3, prog, &sc),
        relation_draft(0x13, "in_programme", rev4, prog, &sc),
        relation_draft(0x14, "problemshift_step", rev1, rev2, &sc),
        relation_draft(0x15, "problemshift_step", rev2, rev3, &sc),
        relation_draft(0x16, "problemshift_step", rev3, rev4, &sc),
        relation_draft(0x17, "hard_core_invariant", prog, hard_inv, &sc),
        relation_draft(0x18, "falsifiable_case", prog, case1, &sc),
        relation_draft(0x19, "falsifiable_case", prog, case2, &sc),
        // Boundary condition present at rev1 and rev2, dropped (shrunk) at rev3!
        relation_draft(0x1a, "has_boundary", rev1, bound1, &sc),
        relation_draft(0x1b, "has_boundary", rev2, bound1, &sc),
        // Waiver added at rev3!
        relation_draft(0x1c, "has_waiver", rev3, waiver1, &sc),
        // File digest drift on case1 -> makes rev-1 verdict stale!
        relation_draft(0x1d, "current_subject_digest", case1, head_digest_ent, &sc),
        // Verdicts:
        // rev-1: case1 passed, hard_inv verified
        verdict_episode_draft(0x20, case1, &make_ov("case1", "passed", "rev-1"), &sc),
        verdict_episode_draft(
            0x21,
            hard_inv,
            &make_ov("hard_inv", "verified", "rev-1"),
            &sc,
        ),
        // rev-2: case1 passed + NOVEL case2 verified (Progressive!)
        verdict_episode_draft(0x22, case1, &make_ov("case1", "passed", "rev-2"), &sc),
        verdict_episode_draft(0x23, case2, &make_ov("case2", "verified", "rev-2"), &sc),
        verdict_episode_draft(
            0x24,
            hard_inv,
            &make_ov("hard_inv", "verified", "rev-2"),
            &sc,
        ),
        // rev-3: waiver added + boundary shrunk (Degenerating!)
        verdict_episode_draft(0x25, case1, &make_ov("case1", "passed", "rev-3"), &sc),
        verdict_episode_draft(
            0x26,
            hard_inv,
            &make_ov("hard_inv", "verified", "rev-3"),
            &sc,
        ),
        // rev-4: hard_core_invariant FAILED (HardCoreBreach!)
        verdict_episode_draft(0x27, hard_inv, &make_ov("hard_inv", "failed", "rev-4"), &sc),
    ];

    let base = ws.current_revision()?;
    let _ = ws.commit(mneme_store::CommitCommand {
        base,
        actor: "lakatos-e2e".to_owned(),
        scope: sc.clone(),
        idempotency_key: "lakatos-seed".to_owned(),
        records,
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;

    let head = ws.current_revision()?;
    let mut service = mneme_datalog::Service::new(&mut ws);
    let build = service.build(mneme_datalog::BuildRequest {
        actor: "lakatos-e2e".to_owned(),
        scope: sc.clone(),
        revision: head,
        bundle,
        limits: mneme_datalog::Limits::default(),
        publish: false,
        incomplete_extents: std::collections::BTreeSet::new(),
        cancellation: None,
        access: mneme_memory::Access::scopes([sc]),
        at: None,
    })?;

    // 1. Editing case1's digest derives stale_verdict for case1 verdicts.
    let stale = service.query_build(&build, mneme_datalog::Query::all("stale_verdict", 32))?;
    assert!(!stale.rows.is_empty());
    assert!(stale.rows.iter().any(|row| row.values[0]
        == mneme_core::RecordId::from_bytes([0x20; 16]).to_value()
        && row.values[1] == case1.to_value()));

    // 2. Lakatosian problemshift classifications across rev1->rev2, rev2->rev3, rev3->rev4.
    let shifts =
        service.query_build(&build, mneme_datalog::Query::all("problemshift_status", 32))?;
    let expected = [
        vec![
            prog.to_value(),
            rev1.to_value(),
            rev2.to_value(),
            mneme_core::Value::symbol("Progressive"),
        ],
        vec![
            prog.to_value(),
            rev2.to_value(),
            rev3.to_value(),
            mneme_core::Value::symbol("Degenerating"),
        ],
        vec![
            prog.to_value(),
            rev3.to_value(),
            rev4.to_value(),
            mneme_core::Value::symbol("HardCoreBreach"),
        ],
    ];
    assert_eq!(shifts.rows.len(), expected.len());
    for want in &expected {
        assert!(
            shifts.rows.iter().any(|row| &row.values == want),
            "missing expected problemshift row: {want:?}"
        );
    }
    Ok(())
}

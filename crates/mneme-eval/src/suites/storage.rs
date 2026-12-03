//! Deterministic offline acceptance suites for storage, cryptographic
//! integrity, compression/deduplication, SQLite metadata projection, and
//! batch/streaming blob imports.

const FIXED_TIME_NANOS: i64 = 10_000;
const RECORD_SCHEMA_VERSION: u32 = 5;
const LARGE_BLOB_REPEAT_BYTES: usize = 72 * 1024;
const SPAN_START_OFFSET: u64 = 16 * 1024 + 137;
const SPAN_END_OFFSET: u64 = 48 * 1024 + 511;
const BITFLIP_MASK: u8 = 0x55;
const FASTCDC_MIN_CHUNK_BYTES: u32 = 1024;
const FASTCDC_NORMAL_CHUNK_BYTES: u32 = 2048;
const FASTCDC_MAX_CHUNK_BYTES: u32 = 4096;
const FASTCDC_MIN_BLOB_BYTES: u64 = 4096;
const DICT_MAX_BYTES: u32 = 4096;
const DICT_SAMPLE_COUNT: usize = 32;
const SHARED_SEGMENT_LEN: usize = 12 * 1024;
const STREAM_BLOB_MAX_BYTES: u64 = 16 * 1024;
const STREAM_BLOB_SMALL_MAX_BYTES: u64 = 64;
const METADATA_PAGE_LIMIT: u32 = 2;
const SPLITMIX_INC: u64 = 0x9E37_79B9_7F4A_7C15;
const SPLITMIX_MUL_A: u64 = 0xBF58_476D_1CE4_E5B9;
const SPLITMIX_MUL_B: u64 = 0x94D0_49BB_1331_11EB;
const SPLITMIX_SHIFT_A: u32 = 30;
const SPLITMIX_SHIFT_B: u32 = 27;
const SPLITMIX_SHIFT_C: u32 = 31;
const RECORD_ID_SEED_A: u8 = 0x31;
const RECORD_ID_SEED_B: u8 = 0x32;
const RECORD_ID_SEED_C: u8 = 0x33;
const RECORD_ID_SEED_D: u8 = 0x34;
const RECORD_ID_SEED_E: u8 = 0x35;
const RECORD_ID_SEED_F: u8 = 0x36;
const REVISION_ID_OFFSET: u8 = 0x40;
const ENTITY_ID_ONE: u8 = 0x71;
const ENTITY_ID_TWO: u8 = 0x72;
const ENTITY_ID_THREE: u8 = 0x73;
const RELATION_ID_ONE: u8 = 0x81;
const FORGET_REV_BYTE: u8 = 0xa1;

/// Execute `storage/integrity` covering BLAKE3 default digests, legacy SHA-256
/// compatibility, `bao-tree` verified span proofs, and `workspace verify`.
pub fn integrity(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(
        fixtures,
        "storage/integrity",
        "storage-integrity",
        |case| match case.id.as_str() {
            "blake3-default-and-legacy-sha256-compat" => blake3_default_and_sha256_compat(),
            "bao-tree-verified-span-and-bitflip-rejection" => bao_tree_verified_span_and_bitflip(),
            "workspace-verify-detects-corruption-and-orphans" => {
                workspace_verify_corruption_and_orphans()
            }
            other => Err(format!("unknown storage/integrity case {other}")),
        },
    )
}

/// Execute `storage/compression` covering Zstd framing, FastCDC chunk
/// deduplication, trained Zstd dictionaries, and erasure boundaries.
pub fn compression(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(
        fixtures,
        "storage/compression",
        "storage-compression",
        |case| match case.id.as_str() {
            "zstd-and-fastcdc-roundtrip-dedup" => zstd_and_fastcdc_roundtrip_dedup(),
            "zstd-dict-and-erasure-boundary" => zstd_dict_and_erasure_boundary(),
            other => Err(format!("unknown storage/compression case {other}")),
        },
    )
}

/// Execute `storage/projection` covering SQLite metadata projection queries,
/// erasure visibility, atomic batch document imports, and bounded file blob
/// streaming.
pub fn projection(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(
        fixtures,
        "storage/projection",
        "storage-projection",
        |case| match case.id.as_str() {
            "sqlite-metadata-projection-queries-and-erasure" => {
                sqlite_metadata_projection_and_erasure()
            }
            "batch-import-and-streaming-blobs" => batch_import_and_streaming_blobs(),
            other => Err(format!("unknown storage/projection case {other}")),
        },
    )
}

fn scope() -> Result<mneme_core::ScopeId, String> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "storage-eval")
        .map_err(|error| error.to_string())
}

fn fresh_workspace() -> Result<(tempfile::TempDir, mneme_store::Workspace), String> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let workspace = mneme_store::Workspace::create(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(FIXED_TIME_NANOS),
            )),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| error.to_string())?;
    Ok((temp, workspace))
}

fn source_payload(content: mneme_core::SourceContent) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (mneme_core::Symbol::from("content"), content.to_value()),
        (
            mneme_core::Symbol::from("acquisition"),
            mneme_core::Acquisition::Imported.to_value(),
        ),
    ])
}

fn source_draft(
    record_seed: u8,
    scope: &mneme_core::ScopeId,
    digest: mneme_core::ContentDigest,
    length_bytes: u64,
    media_type: &str,
) -> Result<mneme_store::RecordDraft, String> {
    let retained = mneme_core::RetainedSource::new(digest, length_bytes, media_type)
        .map_err(|error| error.to_string())?;
    let payload = source_payload(mneme_core::SourceContent::Retained(retained));
    Ok(mneme_store::RecordDraft {
        schema_version: RECORD_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::SourceRevision,
        record_id: mneme_core::RecordId::from_bytes([record_seed; 16]),
        revision_id: source_revision(record_seed),
        predecessor: None,
        scope: scope.clone(),
        payload,
    })
}

fn source_revision(record_seed: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([record_seed.wrapping_add(REVISION_ID_OFFSET); 16])
}

fn commit_inline_blob(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    idempotency_key: &str,
    record: mneme_store::RecordDraft,
    blob: mneme_store::SourceBlobDraft,
) -> Result<(), String> {
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "storage-eval".to_owned(),
            scope: scope.clone(),
            idempotency_key: idempotency_key.to_owned(),
            records: vec![record],
            source_blobs: vec![blob],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn commit_records(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    idempotency_key: &str,
    records: Vec<mneme_store::RecordDraft>,
) -> Result<(), String> {
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "storage-eval".to_owned(),
            scope: scope.clone(),
            idempotency_key: idempotency_key.to_owned(),
            records,
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn deterministic_bytes(len: usize, salt: u64) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(len);
    let mut state = salt.wrapping_add(SPLITMIX_INC);
    while bytes.len() < len {
        state = state.wrapping_add(SPLITMIX_INC);
        let mut mixed = state;
        mixed = (mixed ^ (mixed >> SPLITMIX_SHIFT_A)).wrapping_mul(SPLITMIX_MUL_A);
        mixed = (mixed ^ (mixed >> SPLITMIX_SHIFT_B)).wrapping_mul(SPLITMIX_MUL_B);
        mixed ^= mixed >> SPLITMIX_SHIFT_C;
        let remaining = len.saturating_sub(bytes.len());
        let chunk = mixed.to_le_bytes();
        let take = remaining.min(chunk.len());
        bytes.extend_from_slice(&chunk[..take]);
    }
    bytes
}

fn source_length(bytes: &[u8]) -> Result<u64, String> {
    u64::try_from(bytes.len()).map_err(|_| "length conversion overflow".to_owned())
}

fn require_source_digests(
    default_bytes: &[u8],
    legacy_bytes: &[u8],
) -> Result<(mneme_core::ContentDigest, mneme_core::ContentDigest), String> {
    let blake3_digest = mneme_core::ContentDigest::of_source_bytes(default_bytes);
    if blake3_digest.algorithm() != mneme_core::HashAlgorithm::Blake3 {
        return Err(format!(
            "default ContentDigest algorithm must be Blake3, got {:?}",
            blake3_digest.algorithm()
        ));
    }
    let sha256_digest = mneme_core::ContentDigest::of_source_bytes_with(
        legacy_bytes,
        mneme_core::HashAlgorithm::Sha256,
    );
    if sha256_digest.algorithm() != mneme_core::HashAlgorithm::Sha256 {
        return Err("explicit SHA-256 digest must retain Sha256 algorithm".to_owned());
    }
    Ok((blake3_digest, sha256_digest))
}

fn stage_legacy_blob(
    workspace: &mneme_store::Workspace,
    digest: mneme_core::ContentDigest,
    bytes: &[u8],
) -> Result<(), String> {
    let legacy_path = mneme_store::payload::blob_path(workspace.root(), digest);
    if let Some(parent) = legacy_path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(&legacy_path, bytes).map_err(|error| error.to_string())
}

fn require_blob_bytes(
    workspace: &mneme_store::Workspace,
    digest: mneme_core::ContentDigest,
    expected: &[u8],
    mismatch: &str,
) -> Result<(), String> {
    let actual =
        mneme_store::payload::read(workspace.root(), digest).map_err(|error| error.to_string())?;
    if actual != expected {
        return Err(mismatch.to_owned());
    }
    Ok(())
}

fn require_legacy_span(
    workspace: &mneme_store::Workspace,
    digest: mneme_core::ContentDigest,
) -> Result<(), String> {
    let span = mneme_store::verify_span_range(workspace.root(), digest, 0..6)
        .map_err(|error| error.to_string())?;
    if span != b"Legacy" {
        return Err("legacy SHA-256 span verification returned unexpected bytes".to_owned());
    }
    Ok(())
}

fn inline_text_blob(bytes: &[u8]) -> mneme_store::SourceBlobDraft {
    mneme_store::SourceBlobDraft::inline(bytes.to_vec(), mneme_core::Symbol::from("text/plain"))
}

fn require_blake3_roundtrip(
    workspace: &mneme_store::Workspace,
    digest: mneme_core::ContentDigest,
    expected: &[u8],
) -> Result<(), String> {
    require_blob_bytes(
        workspace,
        digest,
        expected,
        "BLAKE3 blob round-trip bytes differed",
    )
}

fn require_sha256_roundtrip(
    workspace: &mneme_store::Workspace,
    digest: mneme_core::ContentDigest,
    expected: &[u8],
) -> Result<(), String> {
    require_blob_bytes(
        workspace,
        digest,
        expected,
        "legacy SHA-256 blob round-trip bytes differed",
    )
}

fn blake3_default_and_sha256_compat() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let default_bytes = b"BLAKE3 default source payload for deterministic evaluation.\n";
    let legacy_bytes = b"Legacy SHA-256 source payload retained for backwards compatibility.\n";
    let (blake3_digest, sha256_digest) = require_source_digests(default_bytes, legacy_bytes)?;
    commit_blake3_default(&mut workspace, &scope, default_bytes, blake3_digest)?;
    // Stage a legacy SHA-256 blob directly into the content-addressed blob tree
    // and verify both algorithms coexist cleanly through `payload::read`.
    stage_legacy_blob(&workspace, sha256_digest, legacy_bytes)?;
    require_blake3_roundtrip(&workspace, blake3_digest, default_bytes)?;
    require_sha256_roundtrip(&workspace, sha256_digest, legacy_bytes)?;
    require_legacy_span(&workspace, sha256_digest)
}

fn commit_blake3_default(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    bytes: &[u8],
    digest: mneme_core::ContentDigest,
) -> Result<(), String> {
    let byte_len = source_length(bytes)?;
    let record = source_draft(RECORD_ID_SEED_A, scope, digest, byte_len, "text/plain")?;
    let blob = inline_text_blob(bytes);
    commit_inline_blob(workspace, scope, "storage-blake3-default", record, blob)
}

fn span_bounds() -> Result<(usize, usize), String> {
    let start = usize::try_from(SPAN_START_OFFSET)
        .map_err(|_| "span start conversion overflow".to_owned())?;
    let end =
        usize::try_from(SPAN_END_OFFSET).map_err(|_| "span end conversion overflow".to_owned())?;
    Ok((start, end))
}

fn large_blob_len(payload: &[u8]) -> Result<u64, String> {
    let payload_len =
        u64::try_from(payload.len()).map_err(|_| "payload length overflow".to_owned())?;
    if payload_len < mneme_store::outboard::THRESHOLD_BYTES {
        return Err("synthetic blob must exceed bao-tree outboard threshold".to_owned());
    }
    Ok(payload_len)
}

struct LargeBlob {
    digest: mneme_core::ContentDigest,
    payload: Vec<u8>,
    outboard: std::path::PathBuf,
    start: usize,
    end: usize,
}

fn require_outboard(
    workspace: &mneme_store::Workspace,
    digest: mneme_core::ContentDigest,
) -> Result<std::path::PathBuf, String> {
    let _created = mneme_store::ensure_outboard(workspace.root(), digest)
        .map_err(|error| error.to_string())?;
    let outboard = mneme_store::outboard::path(workspace.root(), digest);
    if !outboard.is_file() {
        return Err("expected .obao4 outboard sidecar to be staged for large blob".to_owned());
    }
    Ok(outboard)
}

fn commit_large_blob(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    digest: mneme_core::ContentDigest,
    payload_len: u64,
    payload: &[u8],
) -> Result<(), String> {
    let record = source_draft(
        RECORD_ID_SEED_B,
        scope,
        digest,
        payload_len,
        "application/octet-stream",
    )?;
    let blob = mneme_store::SourceBlobDraft::inline(
        payload.to_vec(),
        mneme_core::Symbol::from("application/octet-stream"),
    );
    commit_inline_blob(workspace, scope, "storage-bao-tree-blob", record, blob)
}

fn seed_large_blob(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<LargeBlob, String> {
    let payload = deterministic_bytes(LARGE_BLOB_REPEAT_BYTES, 7);
    let digest = mneme_core::ContentDigest::of_source_bytes(&payload);
    let payload_len = large_blob_len(&payload)?;
    commit_large_blob(workspace, scope, digest, payload_len, &payload)?;
    let outboard = require_outboard(workspace, digest)?;
    let (start, end) = span_bounds()?;
    Ok(LargeBlob {
        digest,
        payload,
        outboard,
        start,
        end,
    })
}

fn require_verified_span(
    workspace: &mneme_store::Workspace,
    blob: &LargeBlob,
    mismatch: &str,
) -> Result<(), String> {
    let verified = workspace
        .verify_span_range(blob.digest, SPAN_START_OFFSET..SPAN_END_OFFSET)
        .map_err(|error| error.to_string())?;
    if verified != blob.payload[blob.start..blob.end] {
        return Err(mismatch.to_owned());
    }
    Ok(())
}

fn corrupt_blob_at_start(
    workspace: &mneme_store::Workspace,
    blob: &LargeBlob,
) -> Result<(), String> {
    let blob_file = mneme_store::payload::blob_path(workspace.root(), blob.digest);
    let mut corrupted = std::fs::read(&blob_file).map_err(|error| error.to_string())?;
    corrupted[blob.start] ^= BITFLIP_MASK;
    std::fs::write(&blob_file, &corrupted).map_err(|error| error.to_string())
}

fn restore_blob(workspace: &mneme_store::Workspace, blob: &LargeBlob) -> Result<(), String> {
    let blob_file = mneme_store::payload::blob_path(workspace.root(), blob.digest);
    std::fs::write(&blob_file, &blob.payload).map_err(|error| error.to_string())
}

fn require_corrupt_span(
    workspace: &mneme_store::Workspace,
    blob: &LargeBlob,
    mismatch: &str,
) -> Result<(), String> {
    match workspace.verify_span_range(blob.digest, SPAN_START_OFFSET..SPAN_END_OFFSET) {
        Err(mneme_store::Failure::CorruptBlob { .. }) => {}
        other => {
            return Err(format!("{mismatch}, got {other:?}"));
        }
    }
    Ok(())
}

fn corrupt_outboard(outboard: &std::path::Path) -> Result<(), String> {
    let mut bad_outboard = std::fs::read(outboard).map_err(|error| error.to_string())?;
    if let Some(first) = bad_outboard.first_mut() {
        *first ^= BITFLIP_MASK;
    }
    std::fs::write(outboard, &bad_outboard).map_err(|error| error.to_string())
}

fn rebuild_and_require_span(
    workspace: &mneme_store::Workspace,
    blob: &LargeBlob,
) -> Result<(), String> {
    let is_rebuilt = mneme_store::rebuild_outboard(workspace.root(), blob.digest)
        .map_err(|error| error.to_string())?;
    if !is_rebuilt {
        return Err("rebuild_outboard must return true for a large BLAKE3 blob".to_owned());
    }
    require_verified_span(
        workspace,
        blob,
        "span verification failed after deterministic outboard rebuild",
    )
}

fn bao_tree_verified_span_and_bitflip() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let blob = seed_large_blob(&mut workspace, &scope)?;
    require_initial_span_and_corrupt_blob(&workspace, &blob)?;
    require_outboard_corruption_and_rebuild(&workspace, &blob)
}

fn require_initial_span_and_corrupt_blob(
    workspace: &mneme_store::Workspace,
    blob: &LargeBlob,
) -> Result<(), String> {
    require_verified_span(
        workspace,
        blob,
        "verified bao-tree span did not match exact payload slice",
    )?;
    // Flip 1 byte in the canonical blob inside the verified range and confirm fail-closed rejection.
    corrupt_blob_at_start(workspace, blob)?;
    require_corrupt_span(
        workspace,
        blob,
        "corrupted blob span must fail with CorruptBlob",
    )
}

fn require_outboard_corruption_and_rebuild(
    workspace: &mneme_store::Workspace,
    blob: &LargeBlob,
) -> Result<(), String> {
    // Restore canonical blob, flip 1 byte in the `.obao4` outboard, and verify rejection.
    restore_blob(workspace, blob)?;
    corrupt_outboard(&blob.outboard)?;
    require_corrupt_span(
        workspace,
        blob,
        "corrupted outboard sidecar must fail with CorruptBlob",
    )?;
    rebuild_and_require_span(workspace, blob)
}

fn commit_verified_source(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<mneme_core::ContentDigest, String> {
    let bytes = b"Verified workspace source payload for integrity scrubbing.\n";
    let digest = mneme_core::ContentDigest::of_source_bytes(bytes);
    let len = u64::try_from(bytes.len()).map_err(|_| "length overflow".to_owned())?;
    let record = source_draft(RECORD_ID_SEED_C, scope, digest, len, "text/plain")?;
    let blob = mneme_store::SourceBlobDraft::inline(
        bytes.to_vec(),
        mneme_core::Symbol::from("text/plain"),
    );
    commit_inline_blob(workspace, scope, "storage-verify-seed", record, blob)?;
    Ok(digest)
}

fn require_healthy_workspace(workspace: &mneme_store::Workspace) -> Result<(), String> {
    let healthy = mneme_store::verify_workspace(workspace.root(), mneme_store::VerifyMode::Full)
        .map_err(|error| error.to_string())?;
    if !healthy.is_healthy() || healthy.blobs_checked == 0 || healthy.bytes_verified == 0 {
        return Err(format!(
            "clean workspace should verify healthy with checked blobs, got {healthy:?}"
        ));
    }
    Ok(())
}

fn plant_orphan(workspace: &mneme_store::Workspace) -> Result<(), String> {
    // Plant an unreferenced orphan blob and confirm verify surfaces it without false failure.
    let orphan_bytes = b"unreferenced orphan blob payload";
    let orphan_digest = mneme_core::ContentDigest::of_source_bytes(orphan_bytes);
    let orphan_path = mneme_store::payload::blob_path(workspace.root(), orphan_digest);
    if let Some(parent) = orphan_path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(&orphan_path, orphan_bytes).map_err(|error| error.to_string())
}

fn require_orphan_reported(workspace: &mneme_store::Workspace) -> Result<(), String> {
    let with_orphan =
        mneme_store::verify_workspace(workspace.root(), mneme_store::VerifyMode::Full)
            .map_err(|error| error.to_string())?;
    if !with_orphan.is_healthy() || with_orphan.orphans.is_empty() {
        return Err(format!(
            "verify should remain healthy while reporting orphan blobs, got {with_orphan:?}"
        ));
    }
    Ok(())
}

fn corrupt_committed_blob(
    workspace: &mneme_store::Workspace,
    digest: mneme_core::ContentDigest,
) -> Result<(), String> {
    // Corrupt a committed blob and confirm full verify reports an integrity issue.
    let blob_path = mneme_store::payload::blob_path(workspace.root(), digest);
    let mut damaged = std::fs::read(&blob_path).map_err(|error| error.to_string())?;
    if let Some(byte) = damaged.first_mut() {
        *byte ^= BITFLIP_MASK;
    }
    std::fs::write(&blob_path, &damaged).map_err(|error| error.to_string())
}

fn require_digest_mismatch(workspace: &mneme_store::Workspace) -> Result<(), String> {
    let corrupt = mneme_store::verify_workspace(workspace.root(), mneme_store::VerifyMode::Full)
        .map_err(|error| error.to_string())?;
    if corrupt.is_healthy()
        || !corrupt
            .issues
            .iter()
            .any(|issue| issue.kind == mneme_store::IssueKind::DigestMismatch)
    {
        return Err(format!(
            "corrupted blob must report DigestMismatch, got {corrupt:?}"
        ));
    }
    Ok(())
}

fn workspace_verify_corruption_and_orphans() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let digest = commit_verified_source(&mut workspace, &scope)?;
    require_healthy_workspace(&workspace)?;
    plant_orphan(&workspace)?;
    require_orphan_reported(&workspace)?;
    corrupt_committed_blob(&workspace, digest)?;
    require_digest_mismatch(&workspace)
}

struct ChunkSource<'a> {
    record_seed: u8,
    idempotency_key: &'a str,
    overflow: &'a str,
    bytes: &'a [u8],
}

fn fastcdc_config() -> Result<mneme_store::FastCdcConfig, String> {
    mneme_store::FastCdcConfig::from_bounds(
        mneme_store::dedup::FastCdcBounds {
            min_chunk_bytes: FASTCDC_MIN_CHUNK_BYTES,
            normal_chunk_bytes: FASTCDC_NORMAL_CHUNK_BYTES,
            max_chunk_bytes: FASTCDC_MAX_CHUNK_BYTES,
        },
        FASTCDC_MIN_BLOB_BYTES,
    )
    .map_err(|error| error.to_string())
}

fn commit_zstd_text(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    text: &str,
) -> Result<(mneme_core::ContentDigest, u64), String> {
    let bytes = text.as_bytes();
    let digest = mneme_core::ContentDigest::of_source_bytes(bytes);
    let length_bytes = u64::try_from(bytes.len()).map_err(|_| "text length overflow".to_owned())?;
    let record = source_draft(RECORD_ID_SEED_D, scope, digest, length_bytes, "text/plain")?;
    let blob = mneme_store::SourceBlobDraft::inline(
        bytes.to_vec(),
        mneme_core::Symbol::from("text/plain"),
    );
    commit_inline_blob(workspace, scope, "storage-zstd-text", record, blob)?;
    Ok((digest, length_bytes))
}

fn require_zstd_text(
    workspace: &mneme_store::Workspace,
    digest: mneme_core::ContentDigest,
    text: &str,
    length_bytes: u64,
) -> Result<(), String> {
    let zstd_on_disk = std::fs::metadata(mneme_store::payload::blob_path(workspace.root(), digest))
        .map_err(|error| error.to_string())?
        .len();
    if zstd_on_disk >= length_bytes {
        return Err(format!(
            "expected Zstd text blob on disk ({zstd_on_disk}) to shrink below raw ({length_bytes})"
        ));
    }
    let read_text =
        mneme_store::payload::read(workspace.root(), digest).map_err(|error| error.to_string())?;
    if read_text != text.as_bytes() {
        return Err("Zstd blob did not round-trip to identical uncompressed bytes".to_owned());
    }
    Ok(())
}

fn shared_chunk_blobs() -> (Vec<u8>, Vec<u8>) {
    let shared_body = deterministic_bytes(SHARED_SEGMENT_LEN, 19);
    let mut blob_a = b"PREFIX-ALPHA-".to_vec();
    blob_a.extend_from_slice(&shared_body);
    blob_a.extend_from_slice(b"-SUFFIX-ALPHA");
    let mut blob_b = b"PREFIX-BETA--".to_vec();
    blob_b.extend_from_slice(&shared_body);
    blob_b.extend_from_slice(b"-SUFFIX-BETA-");
    (blob_a, blob_b)
}

fn commit_chunk_blob(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    source: ChunkSource<'_>,
) -> Result<mneme_core::ContentDigest, String> {
    let digest = mneme_core::ContentDigest::of_source_bytes(source.bytes);
    let length_bytes = u64::try_from(source.bytes.len()).map_err(|_| source.overflow.to_owned())?;
    let record = source_draft(
        source.record_seed,
        scope,
        digest,
        length_bytes,
        "application/octet-stream",
    )?;
    let blob = mneme_store::SourceBlobDraft::inline(
        source.bytes.to_vec(),
        mneme_core::Symbol::from("application/octet-stream"),
    );
    commit_inline_blob(workspace, scope, source.idempotency_key, record, blob)?;
    Ok(digest)
}

fn commit_fastcdc_a(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    bytes: &[u8],
) -> Result<mneme_core::ContentDigest, String> {
    commit_chunk_blob(
        workspace,
        scope,
        ChunkSource {
            record_seed: RECORD_ID_SEED_E,
            idempotency_key: "storage-fastcdc-a",
            overflow: "len_a overflow",
            bytes,
        },
    )
}

fn commit_fastcdc_b(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    bytes: &[u8],
) -> Result<mneme_core::ContentDigest, String> {
    commit_chunk_blob(
        workspace,
        scope,
        ChunkSource {
            record_seed: RECORD_ID_SEED_F,
            idempotency_key: "storage-fastcdc-b",
            overflow: "len_b overflow",
            bytes,
        },
    )
}

fn fastcdc_chunk_count(bytes: &[u8], config: mneme_store::FastCdcConfig) -> Result<usize, String> {
    let spans = mneme_store::dedup::fastcdc_chunk_spans(bytes, config)
        .map_err(|error| error.to_string())?;
    Ok(spans.len())
}

fn require_chunk_dedup(
    workspace: &mneme_store::Workspace,
    total_spans: usize,
) -> Result<(), String> {
    let chunks_dir = workspace
        .root()
        .join(mneme_store::payload::BLOB_DIRECTORY)
        .join(mneme_store::dedup::CHUNK_DIRECTORY);
    let stored_chunks = count_files_recursive(&chunks_dir)?;
    if stored_chunks == 0 || stored_chunks >= total_spans {
        return Err(format!(
            "expected FastCDC deduplication across shared body: stored_chunks={stored_chunks}, total_spans={total_spans}"
        ));
    }
    Ok(())
}

fn require_chunked_roundtrip(
    workspace: &mneme_store::Workspace,
    digest_a: mneme_core::ContentDigest,
    blob_a: &[u8],
    digest_b: mneme_core::ContentDigest,
    blob_b: &[u8],
) -> Result<(), String> {
    let read_a = mneme_store::payload::read(workspace.root(), digest_a)
        .map_err(|error| error.to_string())?;
    let read_b = mneme_store::payload::read(workspace.root(), digest_b)
        .map_err(|error| error.to_string())?;
    if read_a != blob_a || read_b != blob_b {
        return Err("FastCDC chunked blobs failed exact round-trip".to_owned());
    }
    Ok(())
}

fn require_partial_span(
    workspace: &mneme_store::Workspace,
    digest: mneme_core::ContentDigest,
    blob: &[u8],
) -> Result<(), String> {
    let span = workspace
        .verify_span_range(digest, 1024_u64..5120_u64)
        .map_err(|error| error.to_string())?;
    if span != blob[1024..5120] {
        return Err("FastCDC partial span verification disagreed with canonical slice".to_owned());
    }
    Ok(())
}

fn run_fastcdc_roundtrip(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    config: mneme_store::FastCdcConfig,
) -> Result<(), String> {
    workspace.set_blob_chunking(mneme_store::BlobChunking::FastCdc(config));
    let (blob_a, blob_b) = shared_chunk_blobs();
    let digest_a = commit_fastcdc_a(workspace, scope, &blob_a)?;
    let digest_b = commit_fastcdc_b(workspace, scope, &blob_b)?;
    let total_spans =
        fastcdc_chunk_count(&blob_a, config)?.saturating_add(fastcdc_chunk_count(&blob_b, config)?);
    require_chunk_dedup(workspace, total_spans)?;
    require_chunked_roundtrip(workspace, digest_a, &blob_a, digest_b, &blob_b)?;
    require_partial_span(workspace, digest_a, &blob_a)
}

fn zstd_and_fastcdc_roundtrip_dedup() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let config = fastcdc_config()?;
    workspace.set_blob_compression(mneme_store::BlobCompression::Zstd);
    let text_blob = "Mneme Zstd deterministic text compression line.\n".repeat(128);
    let (text_digest, text_len) = commit_zstd_text(&mut workspace, &scope, &text_blob)?;
    require_zstd_text(&workspace, text_digest, &text_blob, text_len)?;
    run_fastcdc_roundtrip(&mut workspace, &scope, config)
}

fn dictionary_samples() -> Vec<Vec<u8>> {
    (0..DICT_SAMPLE_COUNT)
        .map(|idx| {
            format!(
                "record-kind: source-revision; scope: project:storage-eval; topic: telemetry-entry-{idx:03}; status: active; detail: deterministic repeated dictionary corpus segment.\n"
            )
            .into_bytes()
        })
        .collect()
}

fn install_dictionary(
    workspace: &mut mneme_store::Workspace,
    samples: &[Vec<u8>],
) -> Result<(), String> {
    let sample_refs: Vec<&[u8]> = samples.iter().map(Vec::as_slice).collect();
    let dict_bytes = mneme_store::dedup::train_zstd_dictionary(&sample_refs, DICT_MAX_BYTES)
        .map_err(|error| error.to_string())?;
    let digest = workspace
        .stage_zstd_dictionary(&dict_bytes)
        .map_err(|error| error.to_string())?;
    workspace
        .set_blob_compression(mneme_store::BlobCompression::ZstdDictionary { dictionary: digest });
    Ok(())
}

fn dictionary_target() -> String {
    "record-kind: source-revision; scope: project:storage-eval; topic: telemetry-entry-999; status: active; detail: deterministic repeated dictionary corpus segment.\n"
        .repeat(8)
}

fn commit_dictionary_target(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    record: mneme_store::RecordDraft,
    bytes: &[u8],
) -> Result<(), String> {
    let blob = mneme_store::SourceBlobDraft::inline(
        bytes.to_vec(),
        mneme_core::Symbol::from("text/plain"),
    );
    commit_inline_blob(workspace, scope, "storage-dict-seed", record, blob)
}

fn retention_policy() -> mneme_retention::Policy {
    mneme_retention::Policy {
        version: mneme_retention::POLICY_VERSION.to_owned(),
        retain_assertion_after_prune: true,
        block_content_replay: true,
        retain_withdrawn_evidence_metadata: true,
    }
}

fn forget_source(
    workspace: &mut mneme_store::Workspace,
    scope: mneme_core::ScopeId,
    record_id: mneme_core::RecordId,
) -> Result<(), String> {
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let mut retention = mneme_retention::Engine::new(workspace);
    retention
        .execute(mneme_retention::Request {
            actor: "storage-eval".to_owned(),
            scope,
            base_revision: base,
            idempotency_key: "storage-dict-forget".to_owned(),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(record_id),
            effective: None,
            policy: retention_policy(),
        })
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn require_source_forgotten(
    workspace: &mneme_store::Workspace,
    record_id: mneme_core::RecordId,
) -> Result<(), String> {
    let snapshot = workspace.snapshot().map_err(|error| error.to_string())?;
    if snapshot
        .records
        .iter()
        .any(|rec| rec.record_id == record_id)
    {
        return Err("forgotten Zstd-dictionary source remained in active snapshot".to_owned());
    }
    Ok(())
}

fn require_blob_purged(
    workspace: &mneme_store::Workspace,
    digest: mneme_core::ContentDigest,
    length_bytes: u64,
) -> Result<(), String> {
    let is_still_present =
        mneme_store::payload::blob_is_present(workspace.root(), digest, length_bytes)
            .map_err(|error| error.to_string())?;
    if is_still_present {
        return Err("forgotten unshared Zstd-dictionary blob remained on disk".to_owned());
    }
    Ok(())
}

fn require_dictionary_roundtrip(
    workspace: &mneme_store::Workspace,
    digest: mneme_core::ContentDigest,
    expected: &[u8],
) -> Result<(), String> {
    let read_back =
        mneme_store::payload::read(workspace.root(), digest).map_err(|error| error.to_string())?;
    if read_back != expected {
        return Err("Zstd-dictionary blob failed exact round-trip".to_owned());
    }
    Ok(())
}

fn zstd_dict_and_erasure_boundary() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let target = seed_dictionary_target(&mut workspace, &scope)?;
    // Forget the source record via `mneme_retention` and confirm suppression + blob purge.
    forget_source(&mut workspace, scope, target.record_id)?;
    require_source_forgotten(&workspace, target.record_id)?;
    require_blob_purged(&workspace, target.digest, target.byte_len)
}

struct DictionaryTarget {
    digest: mneme_core::ContentDigest,
    byte_len: u64,
    record_id: mneme_core::RecordId,
}

fn seed_dictionary_target(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<DictionaryTarget, String> {
    install_dictionary_fixture(workspace)?;
    let target_text = dictionary_target();
    let target_bytes = target_text.as_bytes();
    let digest = mneme_core::ContentDigest::of_source_bytes(target_bytes);
    let byte_len =
        u64::try_from(target_bytes.len()).map_err(|_| "target length overflow".to_owned())?;
    let record_id = commit_dictionary_source(workspace, scope, digest, byte_len, target_bytes)?;
    require_dictionary_roundtrip(workspace, digest, target_bytes)?;
    Ok(DictionaryTarget {
        digest,
        byte_len,
        record_id,
    })
}

fn install_dictionary_fixture(workspace: &mut mneme_store::Workspace) -> Result<(), String> {
    let samples = dictionary_samples();
    install_dictionary(workspace, &samples)
}

fn commit_dictionary_source(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    digest: mneme_core::ContentDigest,
    byte_len: u64,
    bytes: &[u8],
) -> Result<mneme_core::RecordId, String> {
    let record = source_draft(RECORD_ID_SEED_A, scope, digest, byte_len, "text/plain")?;
    let record_id = record.record_id;
    commit_dictionary_target(workspace, scope, record, bytes)?;
    Ok(record_id)
}

#[derive(Clone, Copy)]
struct EntityDraftInput<'a> {
    id_byte: u8,
    entity_type: &'a str,
    label: &'a str,
    external_id: Option<&'a str>,
}

fn entity_properties(input: EntityDraftInput<'_>) -> Vec<(mneme_core::Value, mneme_core::Value)> {
    let mut props = Vec::new();
    if let Some(ext) = input.external_id {
        props.push((
            mneme_core::Value::symbol("external-id"),
            mneme_core::Value::string(ext.to_owned()),
        ));
    }
    props
}

fn entity_payload(input: EntityDraftInput<'_>) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol(input.entity_type),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(input.label.to_owned()),
        ),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::dictionary(entity_properties(input)),
        ),
    ])
}

fn entity_draft(
    scope: &mneme_core::ScopeId,
    input: EntityDraftInput<'_>,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: RECORD_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Entity,
        record_id: mneme_core::RecordId::from_bytes([input.id_byte; 16]),
        revision_id: source_revision(input.id_byte),
        predecessor: None,
        scope: scope.clone(),
        payload: entity_payload(input),
    }
}

fn paper_input(
    id_byte: u8,
    label: &'static str,
    external_id: Option<&'static str>,
) -> EntityDraftInput<'static> {
    EntityDraftInput {
        id_byte,
        entity_type: "paper",
        label,
        external_id,
    }
}

fn relation_draft(
    id_byte: u8,
    scope: &mneme_core::ScopeId,
    relation_type: &str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: RECORD_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Relation,
        record_id: mneme_core::RecordId::from_bytes([id_byte; 16]),
        revision_id: mneme_core::RevisionId::from_bytes(
            [id_byte.wrapping_add(REVISION_ID_OFFSET); 16],
        ),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("relation-type"),
                mneme_core::Value::symbol(relation_type),
            ),
            (
                mneme_core::Symbol::from("from"),
                mneme_core::Reference::local(from, mneme_core::RecordKind::Entity).to_value(),
            ),
            (
                mneme_core::Symbol::from("to"),
                mneme_core::Reference::local(to, mneme_core::RecordKind::Entity).to_value(),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary([]),
            ),
        ]),
    }
}

struct ProjectionSeed {
    e1_id: mneme_core::RecordId,
    e2_id: mneme_core::RecordId,
    primary: Vec<mneme_store::RecordDraft>,
    foreign: mneme_store::RecordDraft,
}

fn alpha_paper(scope: &mneme_core::ScopeId) -> mneme_store::RecordDraft {
    entity_draft(
        scope,
        paper_input(ENTITY_ID_ONE, "Alpha Paper", Some("arxiv:2611.00001")),
    )
}

fn beta_paper(scope: &mneme_core::ScopeId) -> mneme_store::RecordDraft {
    entity_draft(
        scope,
        paper_input(ENTITY_ID_TWO, "Beta Paper", Some("arxiv:2611.00002")),
    )
}

fn foreign_paper(scope: &mneme_core::ScopeId) -> mneme_store::RecordDraft {
    entity_draft(
        scope,
        paper_input(ENTITY_ID_THREE, "Foreign Paper", Some("arxiv:2611.99999")),
    )
}

fn projection_seed(
    scope: &mneme_core::ScopeId,
    other_scope: &mneme_core::ScopeId,
) -> ProjectionSeed {
    let e1 = alpha_paper(scope);
    let e2 = beta_paper(scope);
    let e3 = foreign_paper(other_scope);
    let r1 = relation_draft(RELATION_ID_ONE, scope, "cites", e1.record_id, e2.record_id);
    ProjectionSeed {
        e1_id: e1.record_id,
        e2_id: e2.record_id,
        primary: vec![e1, e2, r1],
        foreign: e3,
    }
}

fn require_external_id_lookup(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    e1_id: mneme_core::RecordId,
) -> Result<(), String> {
    let by_ext = workspace
        .query_entities(&mneme_store::EntityQuery {
            scope: Some(scope.clone()),
            entity_type: Some("paper".to_owned()),
            external_id: Some("arxiv:2611.00001".to_owned()),
            after: None,
            limit: Some(METADATA_PAGE_LIMIT),
        })
        .map_err(|error| error.to_string())?;
    if by_ext.items.len() != 1 || by_ext.items[0].record_id != e1_id {
        return Err(format!(
            "external-id lookup returned unexpected page: {by_ext:?}"
        ));
    }
    Ok(())
}

fn require_relation_lookup(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    e1_id: mneme_core::RecordId,
    e2_id: mneme_core::RecordId,
) -> Result<(), String> {
    let rels = workspace
        .query_relations(&mneme_store::RelationQuery {
            scope: Some(scope.clone()),
            relation_type: Some("cites".to_owned()),
            from_id: Some(e1_id),
            to_id: None,
            after: None,
            limit: Some(METADATA_PAGE_LIMIT),
        })
        .map_err(|error| error.to_string())?;
    if rels.items.len() != 1 || rels.items[0].to_id != Some(e2_id) {
        return Err(format!(
            "relation lookup returned unexpected page: {rels:?}"
        ));
    }
    Ok(())
}

fn forget_selector(target: mneme_core::RecordId) -> mneme_store::RetentionSelector {
    mneme_store::RetentionSelector {
        ordinal: 0,
        kind: "entity".to_owned(),
        target: Some(target),
        revision: None,
        digest: None,
    }
}

fn forget_suppression(
    operation_id: String,
    target: mneme_core::RecordId,
    generation: u64,
) -> mneme_store::RetentionSuppression {
    mneme_store::RetentionSuppression {
        operation_id,
        target,
        revision: None,
        target_kind: "entity".to_owned(),
        mode: mneme_store::SuppressionMode::Forgotten,
        content_digest: None,
        generation,
    }
}

fn forget_retention(
    operation_id: String,
    target: mneme_core::RecordId,
    generation: u64,
) -> mneme_store::RetentionCommit {
    mneme_store::RetentionCommit {
        operation_id: operation_id.clone(),
        operation_kind: "forget".to_owned(),
        policy_version: mneme_retention::POLICY_VERSION.to_owned(),
        selectors: vec![forget_selector(target)],
        suppressions: vec![forget_suppression(operation_id, target, generation)],
        locations: Vec::new(),
        retained_metadata: Vec::new(),
    }
}

fn retention_commit(
    base: mneme_core::WorkspaceRevisionId,
    scope: &mneme_core::ScopeId,
    operation_id: String,
    target: mneme_core::RecordId,
    generation: u64,
) -> mneme_store::CommitCommand {
    mneme_store::CommitCommand {
        base,
        actor: "storage-eval".to_owned(),
        scope: scope.clone(),
        idempotency_key: operation_id.clone(),
        records: Vec::new(),
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: Some(forget_retention(operation_id, target, generation)),
    }
}

fn forget_entity(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    target: mneme_core::RecordId,
) -> Result<(), String> {
    // Forget e2 via retention barrier commit and verify metadata projection removes it immediately.
    let (forget_base, next_gen) = forget_barrier(workspace)?;
    let op_id = format!("metadata-forget-{FORGET_REV_BYTE}");
    workspace
        .commit(retention_commit(
            forget_base,
            scope,
            op_id,
            target,
            next_gen,
        ))
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn forget_barrier(
    workspace: &mneme_store::Workspace,
) -> Result<(mneme_core::WorkspaceRevisionId, u64), String> {
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let generation = workspace
        .eligibility_generation()
        .map_err(|error| error.to_string())?
        .saturating_add(1);
    Ok((base, generation))
}

fn require_after_forget(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    e1_id: mneme_core::RecordId,
) -> Result<(), String> {
    let after_forget = workspace
        .query_entities(&mneme_store::EntityQuery {
            scope: Some(scope.clone()),
            entity_type: Some("paper".to_owned()),
            external_id: None,
            after: None,
            limit: Some(METADATA_PAGE_LIMIT),
        })
        .map_err(|error| error.to_string())?;
    if after_forget.items.len() != 1 || after_forget.items[0].record_id != e1_id {
        return Err(format!(
            "forgotten entity must vanish from metadata projection, got {after_forget:?}"
        ));
    }
    Ok(())
}

fn sqlite_metadata_projection_and_erasure() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let (scope, e1_id, e2_id) = commit_projection_seed(&mut workspace)?;
    require_external_id_lookup(&workspace, &scope, e1_id)?;
    require_relation_lookup(&workspace, &scope, e1_id, e2_id)?;
    forget_entity(&mut workspace, &scope, e2_id)?;
    require_after_forget(&workspace, &scope, e1_id)
}

fn commit_projection_seed(
    workspace: &mut mneme_store::Workspace,
) -> Result<
    (
        mneme_core::ScopeId,
        mneme_core::RecordId,
        mneme_core::RecordId,
    ),
    String,
> {
    let scope = scope()?;
    let other_scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "other-scope")
        .map_err(|error| error.to_string())?;
    let seed = projection_seed(&scope, &other_scope);
    let ids = (seed.e1_id, seed.e2_id);
    commit_projection_records(workspace, &scope, &other_scope, seed)?;
    Ok((scope, ids.0, ids.1))
}

fn commit_projection_records(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    other_scope: &mneme_core::ScopeId,
    seed: ProjectionSeed,
) -> Result<(), String> {
    commit_records(workspace, scope, "metadata-seed-primary", seed.primary)?;
    commit_records(
        workspace,
        other_scope,
        "metadata-seed-other",
        vec![seed.foreign],
    )
}

fn write_batch_notes(root: &std::path::Path) -> Result<(), String> {
    let working = root.join(mneme_store::payload::WORKING_DIRECTORY);
    std::fs::create_dir_all(&working).map_err(|error| error.to_string())?;
    std::fs::write(
        working.join("notes-one.adoc"),
        "= First Note\n\nBatch imported note one.\n",
    )
    .map_err(|error| error.to_string())?;
    std::fs::write(
        working.join("notes-two.adoc"),
        "= Second Note\n\nBatch imported note two.\n",
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

fn batch_document_policy() -> mneme_doc::DocumentPolicy {
    mneme_doc::DocumentPolicy {
        allowed_roots: vec![String::new()],
        max_depth: 8,
        max_inputs: 64,
        max_total_source_bytes: 4 * 1024 * 1024,
        max_expanded_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

fn batch_render_config() -> mneme_doc::RenderConfig {
    mneme_doc::RenderConfig {
        version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
        include_entity_metadata: true,
        max_output_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

fn batch_import_request(
    scope: mneme_core::ScopeId,
    base_revision: mneme_core::WorkspaceRevisionId,
) -> mneme_doc::BatchImportRequest {
    mneme_doc::BatchImportRequest {
        actor: "storage-eval".to_owned(),
        scope,
        base_revision,
        idempotency_key: "batch-import-two-docs".to_owned(),
        documents: vec![
            mneme_doc::BatchDocument {
                document_id: None,
                path: "notes-one.adoc".to_owned(),
                title: Some("First Note".to_owned()),
            },
            mneme_doc::BatchDocument {
                document_id: None,
                path: "notes-two.adoc".to_owned(),
                title: Some("Second Note".to_owned()),
            },
        ],
        policy: batch_document_policy(),
        render_config: batch_render_config(),
    }
}

fn import_batch(
    workspace: &mut mneme_store::Workspace,
    request: mneme_doc::BatchImportRequest,
) -> Result<Vec<mneme_doc::DocumentRevision>, String> {
    let mut docs = mneme_doc::Documents::new(workspace);
    docs.import_working_files(request)
        .map_err(|error| error.to_string())
}

fn require_batch_result(
    workspace: &mneme_store::Workspace,
    before_seq: u64,
    revisions: &[mneme_doc::DocumentRevision],
) -> Result<(), String> {
    if revisions.len() != 2 {
        return Err(format!(
            "expected 2 batch-imported revisions, got {}",
            revisions.len()
        ));
    }
    let after_seq = workspace
        .current_sequence()
        .map_err(|error| error.to_string())?;
    if after_seq != before_seq.saturating_add(1) {
        return Err(format!(
            "batch import must commit atomically in 1 revision: before={before_seq}, after={after_seq}"
        ));
    }
    Ok(())
}

fn require_document_page(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<(), String> {
    let doc_page = workspace
        .query_documents(&mneme_store::DocumentQuery {
            scope: Some(scope.clone()),
            path: None,
            after: None,
            limit: Some(METADATA_PAGE_LIMIT),
        })
        .map_err(|error| error.to_string())?;
    if doc_page.items.len() != 2 {
        return Err(format!(
            "expected 2 projected documents after batch import, got {}",
            doc_page.items.len()
        ));
    }
    Ok(())
}

fn streamed_file(temp: &std::path::Path) -> Result<(std::path::PathBuf, String), String> {
    // Stream a source blob from disk using `SourceBlobDraft::from_file_bounded`.
    let external_file = temp.join("streamed.txt");
    let streamed_bytes = "Streaming blob line for deterministic verification.\n".repeat(40);
    std::fs::write(&external_file, streamed_bytes.as_bytes()).map_err(|error| error.to_string())?;
    Ok((external_file, streamed_bytes))
}

fn require_stream_ceiling(external_file: &std::path::Path) -> Result<(), String> {
    // Reject when file exceeds the declared ceiling.
    if mneme_store::SourceBlobDraft::from_file_bounded(
        external_file,
        mneme_core::Symbol::from("text/plain"),
        STREAM_BLOB_SMALL_MAX_BYTES,
    )
    .is_ok()
    {
        return Err("from_file_bounded must refuse files exceeding max_bytes".to_owned());
    }
    Ok(())
}

fn streamed_source_blob(
    external_file: &std::path::Path,
    expected: &str,
) -> Result<(mneme_store::SourceBlobDraft, mneme_core::ContentDigest), String> {
    let streamed_draft = mneme_store::SourceBlobDraft::from_file_bounded(
        external_file,
        mneme_core::Symbol::from("text/plain"),
        STREAM_BLOB_MAX_BYTES,
    )
    .map_err(|error| error.to_string())?;
    let expected_digest = mneme_core::ContentDigest::of_source_bytes(expected.as_bytes());
    if streamed_draft.digest() != expected_digest {
        return Err("streamed blob digest disagreed with in-memory BLAKE3 digest".to_owned());
    }
    Ok((streamed_draft, expected_digest))
}

fn commit_streamed_source(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    draft: mneme_store::SourceBlobDraft,
    digest: mneme_core::ContentDigest,
) -> Result<(), String> {
    let streamed_len = draft.byte_length();
    let record = source_draft(RECORD_ID_SEED_A, scope, digest, streamed_len, "text/plain")?;
    commit_inline_blob(workspace, scope, "streamed-blob-commit", record, draft)
}

fn require_streamed_bytes(
    workspace: &mneme_store::Workspace,
    digest: mneme_core::ContentDigest,
    expected: &str,
) -> Result<(), String> {
    let read_streamed =
        mneme_store::payload::read(workspace.root(), digest).map_err(|error| error.to_string())?;
    if read_streamed != expected.as_bytes() {
        return Err("streamed blob committed bytes disagreed with source file".to_owned());
    }
    Ok(())
}

fn run_batch_import(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<(), String> {
    let before_seq = workspace
        .current_sequence()
        .map_err(|error| error.to_string())?;
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let request = batch_import_request(scope.clone(), base);
    let revisions = import_batch(workspace, request)?;
    require_batch_result(workspace, before_seq, &revisions)?;
    require_document_page(workspace, scope)
}

fn batch_import_and_streaming_blobs() -> Result<(), String> {
    let (temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    write_batch_notes(workspace.root())?;
    run_batch_import(&mut workspace, &scope)?;
    let (external_file, streamed_bytes) = streamed_file(temp.path())?;
    require_stream_ceiling(&external_file)?;
    let (streamed_draft, expected_digest) = streamed_source_blob(&external_file, &streamed_bytes)?;
    commit_streamed_source(&mut workspace, &scope, streamed_draft, expected_digest)?;
    require_streamed_bytes(&workspace, expected_digest, &streamed_bytes)
}

fn read_directory(dir: &std::path::Path) -> Result<std::fs::ReadDir, String> {
    std::fs::read_dir(dir).map_err(|error| error.to_string())
}

fn count_files_recursive(dir: &std::path::Path) -> Result<usize, String> {
    if !dir.exists() {
        return Ok(0);
    }
    let mut stack = vec![dir.to_path_buf()];
    let mut count = 0_usize;
    while let Some(current) = stack.pop() {
        for entry in read_directory(&current)? {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                count = count.saturating_add(1);
            }
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    #[derive(Clone, Copy)]
    struct RegisteredSuite<'a> {
        suite: &'a str,
        relative: &'a str,
    }

    fn fixture_root() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/evaluation")
    }

    fn registered_fixture(registered: RegisteredSuite<'_>) -> crate::cases::ResolvedFixture {
        let root = fixture_root();
        let path = root.join(registered.relative);
        crate::cases::ResolvedFixture {
            entry: crate::cases::FixtureEntry {
                id: registered.suite.replace('/', "-"),
                suite: registered.suite.to_owned(),
                path: registered.relative.to_owned(),
                description: String::new(),
            },
            path,
        }
    }

    fn run_registered(registered: RegisteredSuite<'_>, runner: super::super::Executor) {
        let suite = registered.suite;
        let root = fixture_root();
        let outcome = runner(&root, &[registered_fixture(registered)]).expect("suite executes");
        assert_eq!(
            outcome.status,
            crate::summary::Status::Passed,
            "suite {suite} failed: {:?}",
            outcome.cases
        );
        assert!(!outcome.cases.is_empty(), "suite {suite} ran zero cases");
    }

    #[test]
    fn integrity_suite_passes() {
        run_registered(
            RegisteredSuite {
                suite: "storage/integrity",
                relative: "storage/integrity.json",
            },
            super::integrity,
        );
    }

    #[test]
    fn compression_suite_passes() {
        run_registered(
            RegisteredSuite {
                suite: "storage/compression",
                relative: "storage/compression.json",
            },
            super::compression,
        );
    }

    #[test]
    fn projection_suite_passes() {
        run_registered(
            RegisteredSuite {
                suite: "storage/projection",
                relative: "storage/projection.json",
            },
            super::projection,
        );
    }
}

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

fn source_draft(
    record_seed: u8,
    scope: &mneme_core::ScopeId,
    digest: mneme_core::ContentDigest,
    length_bytes: u64,
    media_type: &str,
) -> Result<mneme_store::RecordDraft, String> {
    let retained = mneme_core::RetainedSource::new(digest, length_bytes, media_type)
        .map_err(|error| error.to_string())?;
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("content"),
            mneme_core::SourceContent::Retained(retained).to_value(),
        ),
        (
            mneme_core::Symbol::from("acquisition"),
            mneme_core::Acquisition::Imported.to_value(),
        ),
    ]);
    Ok(mneme_store::RecordDraft {
        schema_version: RECORD_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::SourceRevision,
        record_id: mneme_core::RecordId::from_bytes([record_seed; 16]),
        revision_id: mneme_core::RevisionId::from_bytes(
            [record_seed.wrapping_add(REVISION_ID_OFFSET); 16],
        ),
        predecessor: None,
        scope: scope.clone(),
        payload,
    })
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

fn blake3_default_and_sha256_compat() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let default_bytes = b"BLAKE3 default source payload for deterministic evaluation.\n";
    let legacy_bytes = b"Legacy SHA-256 source payload retained for backwards compatibility.\n";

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

    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let blake3_len =
        u64::try_from(default_bytes.len()).map_err(|_| "length conversion overflow".to_owned())?;
    let record = source_draft(
        RECORD_ID_SEED_A,
        &scope,
        blake3_digest,
        blake3_len,
        "text/plain",
    )?;
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "storage-eval".to_owned(),
            scope: scope.clone(),
            idempotency_key: "storage-blake3-default".to_owned(),
            records: vec![record],
            source_blobs: vec![mneme_store::SourceBlobDraft::inline(
                default_bytes.to_vec(),
                mneme_core::Symbol::from("text/plain"),
            )],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|error| error.to_string())?;

    // Stage a legacy SHA-256 blob directly into the content-addressed blob tree
    // and verify both algorithms coexist cleanly through `payload::read`.
    let legacy_path = mneme_store::payload::blob_path(workspace.root(), sha256_digest);
    if let Some(parent) = legacy_path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(&legacy_path, legacy_bytes).map_err(|error| error.to_string())?;

    let read_blake3 = mneme_store::payload::read(workspace.root(), blake3_digest)
        .map_err(|error| error.to_string())?;
    if read_blake3 != default_bytes {
        return Err("BLAKE3 blob round-trip bytes differed".to_owned());
    }
    let read_legacy = mneme_store::payload::read(workspace.root(), sha256_digest)
        .map_err(|error| error.to_string())?;
    if read_legacy != legacy_bytes {
        return Err("legacy SHA-256 blob round-trip bytes differed".to_owned());
    }
    let legacy_span = mneme_store::verify_span_range(workspace.root(), sha256_digest, 0..6)
        .map_err(|error| error.to_string())?;
    if legacy_span != b"Legacy" {
        return Err("legacy SHA-256 span verification returned unexpected bytes".to_owned());
    }
    Ok(())
}

fn commit_large_source(
    workspace: &mut mneme_store::Workspace,
    base: mneme_core::WorkspaceRevisionId,
    scope: mneme_core::ScopeId,
    record: mneme_store::RecordDraft,
    payload: &[u8],
) -> Result<(), String> {
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "storage-eval".to_owned(),
            scope,
            idempotency_key: "storage-bao-tree-blob".to_owned(),
            records: vec![record],
            source_blobs: vec![mneme_store::SourceBlobDraft::inline(
                payload.to_vec(),
                mneme_core::Symbol::from("application/octet-stream"),
            )],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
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

fn bao_tree_verified_span_and_bitflip() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let payload = deterministic_bytes(LARGE_BLOB_REPEAT_BYTES, 7);
    let digest = mneme_core::ContentDigest::of_source_bytes(&payload);
    let payload_len = large_blob_len(&payload)?;

    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let record = source_draft(
        RECORD_ID_SEED_B,
        &scope,
        digest,
        payload_len,
        "application/octet-stream",
    )?;
    commit_large_source(&mut workspace, base, scope, record, &payload)?;

    let _created = mneme_store::ensure_outboard(workspace.root(), digest)
        .map_err(|error| error.to_string())?;
    let outboard_file = mneme_store::outboard::path(workspace.root(), digest);
    if !outboard_file.is_file() {
        return Err("expected .obao4 outboard sidecar to be staged for large blob".to_owned());
    }

    let (start_idx, end_idx) = span_bounds()?;
    let verified = workspace
        .verify_span_range(digest, SPAN_START_OFFSET..SPAN_END_OFFSET)
        .map_err(|error| error.to_string())?;
    if verified != payload[start_idx..end_idx] {
        return Err("verified bao-tree span did not match exact payload slice".to_owned());
    }

    // Flip 1 byte in the canonical blob inside the verified range and confirm fail-closed rejection.
    let blob_file = mneme_store::payload::blob_path(workspace.root(), digest);
    let mut corrupted = std::fs::read(&blob_file).map_err(|error| error.to_string())?;
    corrupted[start_idx] ^= BITFLIP_MASK;
    std::fs::write(&blob_file, &corrupted).map_err(|error| error.to_string())?;

    match workspace.verify_span_range(digest, SPAN_START_OFFSET..SPAN_END_OFFSET) {
        Err(mneme_store::Failure::CorruptBlob { .. }) => {}
        other => {
            return Err(format!(
                "corrupted blob span must fail with CorruptBlob, got {other:?}"
            ));
        }
    }

    // Restore canonical blob, flip 1 byte in the `.obao4` outboard, and verify rejection.
    std::fs::write(&blob_file, &payload).map_err(|error| error.to_string())?;
    let mut bad_outboard = std::fs::read(&outboard_file).map_err(|error| error.to_string())?;
    if let Some(first) = bad_outboard.first_mut() {
        *first ^= BITFLIP_MASK;
    }
    std::fs::write(&outboard_file, &bad_outboard).map_err(|error| error.to_string())?;
    match workspace.verify_span_range(digest, SPAN_START_OFFSET..SPAN_END_OFFSET) {
        Err(mneme_store::Failure::CorruptBlob { .. }) => {}
        other => {
            return Err(format!(
                "corrupted outboard sidecar must fail with CorruptBlob, got {other:?}"
            ));
        }
    }

    // Rebuilding the outboard deterministically restores span verification.
    let is_rebuilt = mneme_store::rebuild_outboard(workspace.root(), digest)
        .map_err(|error| error.to_string())?;
    if !is_rebuilt {
        return Err("rebuild_outboard must return true for a large BLAKE3 blob".to_owned());
    }
    let restored = workspace
        .verify_span_range(digest, SPAN_START_OFFSET..SPAN_END_OFFSET)
        .map_err(|error| error.to_string())?;
    if restored != payload[start_idx..end_idx] {
        return Err("span verification failed after deterministic outboard rebuild".to_owned());
    }
    Ok(())
}

fn workspace_verify_corruption_and_orphans() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let bytes = b"Verified workspace source payload for integrity scrubbing.\n";
    let digest = mneme_core::ContentDigest::of_source_bytes(bytes);
    let len = u64::try_from(bytes.len()).map_err(|_| "length overflow".to_owned())?;
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let record = source_draft(RECORD_ID_SEED_C, &scope, digest, len, "text/plain")?;
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "storage-eval".to_owned(),
            scope,
            idempotency_key: "storage-verify-seed".to_owned(),
            records: vec![record],
            source_blobs: vec![mneme_store::SourceBlobDraft::inline(
                bytes.to_vec(),
                mneme_core::Symbol::from("text/plain"),
            )],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|error| error.to_string())?;

    let healthy = mneme_store::verify_workspace(workspace.root(), mneme_store::VerifyMode::Full)
        .map_err(|error| error.to_string())?;
    if !healthy.is_healthy() || healthy.blobs_checked == 0 || healthy.bytes_verified == 0 {
        return Err(format!(
            "clean workspace should verify healthy with checked blobs, got {healthy:?}"
        ));
    }

    // Plant an unreferenced orphan blob and confirm verify surfaces it without false failure.
    let orphan_bytes = b"unreferenced orphan blob payload";
    let orphan_digest = mneme_core::ContentDigest::of_source_bytes(orphan_bytes);
    let orphan_path = mneme_store::payload::blob_path(workspace.root(), orphan_digest);
    if let Some(parent) = orphan_path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(&orphan_path, orphan_bytes).map_err(|error| error.to_string())?;

    let with_orphan =
        mneme_store::verify_workspace(workspace.root(), mneme_store::VerifyMode::Full)
            .map_err(|error| error.to_string())?;
    if !with_orphan.is_healthy() || with_orphan.orphans.is_empty() {
        return Err(format!(
            "verify should remain healthy while reporting orphan blobs, got {with_orphan:?}"
        ));
    }

    // Corrupt a committed blob and confirm full verify reports an integrity issue.
    let blob_path = mneme_store::payload::blob_path(workspace.root(), digest);
    let mut damaged = std::fs::read(&blob_path).map_err(|error| error.to_string())?;
    if let Some(byte) = damaged.first_mut() {
        *byte ^= BITFLIP_MASK;
    }
    std::fs::write(&blob_path, &damaged).map_err(|error| error.to_string())?;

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

fn zstd_and_fastcdc_roundtrip_dedup() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let cdc_config = mneme_store::FastCdcConfig::from_bounds(
        mneme_store::dedup::FastCdcBounds {
            min_chunk_bytes: FASTCDC_MIN_CHUNK_BYTES,
            normal_chunk_bytes: FASTCDC_NORMAL_CHUNK_BYTES,
            max_chunk_bytes: FASTCDC_MAX_CHUNK_BYTES,
        },
        FASTCDC_MIN_BLOB_BYTES,
    )
    .map_err(|error| error.to_string())?;

    workspace.set_blob_compression(mneme_store::BlobCompression::Zstd);
    let text_blob = "Mneme Zstd deterministic text compression line.\n".repeat(128);
    let text_bytes = text_blob.as_bytes();
    let text_digest = mneme_core::ContentDigest::of_source_bytes(text_bytes);
    let text_len =
        u64::try_from(text_bytes.len()).map_err(|_| "text length overflow".to_owned())?;
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "storage-eval".to_owned(),
            scope: scope.clone(),
            idempotency_key: "storage-zstd-text".to_owned(),
            records: vec![source_draft(
                RECORD_ID_SEED_D,
                &scope,
                text_digest,
                text_len,
                "text/plain",
            )?],
            source_blobs: vec![mneme_store::SourceBlobDraft::inline(
                text_bytes.to_vec(),
                mneme_core::Symbol::from("text/plain"),
            )],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|error| error.to_string())?;

    let zstd_on_disk = std::fs::metadata(mneme_store::payload::blob_path(
        workspace.root(),
        text_digest,
    ))
    .map_err(|error| error.to_string())?
    .len();
    if zstd_on_disk >= text_len {
        return Err(format!(
            "expected Zstd text blob on disk ({zstd_on_disk}) to shrink below raw ({text_len})"
        ));
    }
    let read_text = mneme_store::payload::read(workspace.root(), text_digest)
        .map_err(|error| error.to_string())?;
    if read_text != text_bytes {
        return Err("Zstd blob did not round-trip to identical uncompressed bytes".to_owned());
    }

    // Enable FastCDC chunking and commit two large blobs sharing a large common body.
    workspace.set_blob_chunking(mneme_store::BlobChunking::FastCdc(cdc_config));
    let shared_body = deterministic_bytes(SHARED_SEGMENT_LEN, 19);
    let mut blob_a = b"PREFIX-ALPHA-".to_vec();
    blob_a.extend_from_slice(&shared_body);
    blob_a.extend_from_slice(b"-SUFFIX-ALPHA");
    let mut blob_b = b"PREFIX-BETA--".to_vec();
    blob_b.extend_from_slice(&shared_body);
    blob_b.extend_from_slice(b"-SUFFIX-BETA-");

    let digest_a = mneme_core::ContentDigest::of_source_bytes(&blob_a);
    let digest_b = mneme_core::ContentDigest::of_source_bytes(&blob_b);
    let len_a = u64::try_from(blob_a.len()).map_err(|_| "len_a overflow".to_owned())?;
    let len_b = u64::try_from(blob_b.len()).map_err(|_| "len_b overflow".to_owned())?;

    let base_a = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    workspace
        .commit(mneme_store::CommitCommand {
            base: base_a,
            actor: "storage-eval".to_owned(),
            scope: scope.clone(),
            idempotency_key: "storage-fastcdc-a".to_owned(),
            records: vec![source_draft(
                RECORD_ID_SEED_E,
                &scope,
                digest_a,
                len_a,
                "application/octet-stream",
            )?],
            source_blobs: vec![mneme_store::SourceBlobDraft::inline(
                blob_a.clone(),
                mneme_core::Symbol::from("application/octet-stream"),
            )],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|error| error.to_string())?;

    let spans_a = mneme_store::dedup::fastcdc_chunk_spans(&blob_a, cdc_config)
        .map_err(|error| error.to_string())?;
    let spans_b = mneme_store::dedup::fastcdc_chunk_spans(&blob_b, cdc_config)
        .map_err(|error| error.to_string())?;

    let base_b = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    workspace
        .commit(mneme_store::CommitCommand {
            base: base_b,
            actor: "storage-eval".to_owned(),
            scope: scope.clone(),
            idempotency_key: "storage-fastcdc-b".to_owned(),
            records: vec![source_draft(
                RECORD_ID_SEED_F,
                &scope,
                digest_b,
                len_b,
                "application/octet-stream",
            )?],
            source_blobs: vec![mneme_store::SourceBlobDraft::inline(
                blob_b.clone(),
                mneme_core::Symbol::from("application/octet-stream"),
            )],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|error| error.to_string())?;

    let chunks_dir = workspace
        .root()
        .join(mneme_store::payload::BLOB_DIRECTORY)
        .join(mneme_store::dedup::CHUNK_DIRECTORY);
    let stored_chunks = count_files_recursive(&chunks_dir)?;
    let total_spans = spans_a.len().saturating_add(spans_b.len());
    if stored_chunks == 0 || stored_chunks >= total_spans {
        return Err(format!(
            "expected FastCDC deduplication across shared body: stored_chunks={stored_chunks}, total_spans={total_spans}"
        ));
    }

    let read_a = mneme_store::payload::read(workspace.root(), digest_a)
        .map_err(|error| error.to_string())?;
    let read_b = mneme_store::payload::read(workspace.root(), digest_b)
        .map_err(|error| error.to_string())?;
    if read_a != blob_a || read_b != blob_b {
        return Err("FastCDC chunked blobs failed exact round-trip".to_owned());
    }
    let slice_start = 1024_u64;
    let slice_end = 5120_u64;
    let span_a = workspace
        .verify_span_range(digest_a, slice_start..slice_end)
        .map_err(|error| error.to_string())?;
    if span_a != blob_a[1024..5120] {
        return Err("FastCDC partial span verification disagreed with canonical slice".to_owned());
    }
    Ok(())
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

fn commit_dictionary_source(
    workspace: &mut mneme_store::Workspace,
    base: mneme_core::WorkspaceRevisionId,
    scope: &mneme_core::ScopeId,
    record: mneme_store::RecordDraft,
    target_bytes: &[u8],
) -> Result<(), String> {
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "storage-eval".to_owned(),
            scope: scope.clone(),
            idempotency_key: "storage-dict-seed".to_owned(),
            records: vec![record],
            source_blobs: vec![mneme_store::SourceBlobDraft::inline(
                target_bytes.to_vec(),
                mneme_core::Symbol::from("text/plain"),
            )],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn zstd_dict_and_erasure_boundary() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let samples = dictionary_samples();
    install_dictionary(&mut workspace, &samples)?;

    let target_text =
        "record-kind: source-revision; scope: project:storage-eval; topic: telemetry-entry-999; status: active; detail: deterministic repeated dictionary corpus segment.\n"
            .repeat(8);
    let target_bytes = target_text.as_bytes();
    let target_digest = mneme_core::ContentDigest::of_source_bytes(target_bytes);
    let target_len =
        u64::try_from(target_bytes.len()).map_err(|_| "target length overflow".to_owned())?;
    let record = source_draft(
        RECORD_ID_SEED_A,
        &scope,
        target_digest,
        target_len,
        "text/plain",
    )?;
    let source_record_id = record.record_id;

    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    commit_dictionary_source(&mut workspace, base, &scope, record, target_bytes)?;

    let read_back = mneme_store::payload::read(workspace.root(), target_digest)
        .map_err(|error| error.to_string())?;
    if read_back != target_bytes {
        return Err("Zstd-dictionary blob failed exact round-trip".to_owned());
    }

    // Forget the source record via `mneme_retention` and confirm suppression + blob purge.
    let base_forget = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let mut retention = mneme_retention::Engine::new(&mut workspace);
    retention
        .execute(mneme_retention::Request {
            actor: "storage-eval".to_owned(),
            scope,
            base_revision: base_forget,
            idempotency_key: "storage-dict-forget".to_owned(),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(source_record_id),
            effective: None,
            policy: mneme_retention::Policy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        })
        .map_err(|error| error.to_string())?;

    let snapshot = workspace.snapshot().map_err(|error| error.to_string())?;
    if snapshot
        .records
        .iter()
        .any(|rec| rec.record_id == source_record_id)
    {
        return Err("forgotten Zstd-dictionary source remained in active snapshot".to_owned());
    }
    let is_still_present =
        mneme_store::payload::blob_is_present(workspace.root(), target_digest, target_len)
            .map_err(|error| error.to_string())?;
    if is_still_present {
        return Err("forgotten unshared Zstd-dictionary blob remained on disk".to_owned());
    }
    Ok(())
}

fn entity_draft(
    id_byte: u8,
    scope: &mneme_core::ScopeId,
    entity_type: &str,
    label: &str,
    external_id: Option<&str>,
) -> mneme_store::RecordDraft {
    let mut props = Vec::new();
    if let Some(ext) = external_id {
        props.push((
            mneme_core::Value::symbol("external-id"),
            mneme_core::Value::string(ext.to_owned()),
        ));
    }
    mneme_store::RecordDraft {
        schema_version: RECORD_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Entity,
        record_id: mneme_core::RecordId::from_bytes([id_byte; 16]),
        revision_id: mneme_core::RevisionId::from_bytes(
            [id_byte.wrapping_add(REVISION_ID_OFFSET); 16],
        ),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol(entity_type),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(label.to_owned()),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary(props),
            ),
        ]),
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

fn sqlite_metadata_projection_and_erasure() -> Result<(), String> {
    let (_temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let other_scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "other-scope")
        .map_err(|error| error.to_string())?;

    let e1 = entity_draft(
        ENTITY_ID_ONE,
        &scope,
        "paper",
        "Alpha Paper",
        Some("arxiv:2611.00001"),
    );
    let e2 = entity_draft(
        ENTITY_ID_TWO,
        &scope,
        "paper",
        "Beta Paper",
        Some("arxiv:2611.00002"),
    );
    let e3 = entity_draft(
        ENTITY_ID_THREE,
        &other_scope,
        "paper",
        "Foreign Paper",
        Some("arxiv:2611.99999"),
    );
    let r1 = relation_draft(RELATION_ID_ONE, &scope, "cites", e1.record_id, e2.record_id);

    let e1_id = e1.record_id;
    let e2_id = e2.record_id;

    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "storage-eval".to_owned(),
            scope: scope.clone(),
            idempotency_key: "metadata-seed-primary".to_owned(),
            records: vec![e1, e2, r1],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|error| error.to_string())?;

    let base_other = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    workspace
        .commit(mneme_store::CommitCommand {
            base: base_other,
            actor: "storage-eval".to_owned(),
            scope: other_scope,
            idempotency_key: "metadata-seed-other".to_owned(),
            records: vec![e3],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|error| error.to_string())?;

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

    // Forget e2 via retention barrier commit and verify metadata projection removes it immediately.
    let forget_base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let next_gen = workspace
        .eligibility_generation()
        .map_err(|error| error.to_string())?
        .saturating_add(1);
    let op_id = format!("metadata-forget-{FORGET_REV_BYTE}");
    workspace
        .commit(mneme_store::CommitCommand {
            base: forget_base,
            actor: "storage-eval".to_owned(),
            scope: scope.clone(),
            idempotency_key: op_id.clone(),
            records: Vec::new(),
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: Some(mneme_store::RetentionCommit {
                operation_id: op_id.clone(),
                operation_kind: "forget".to_owned(),
                policy_version: mneme_retention::POLICY_VERSION.to_owned(),
                selectors: vec![mneme_store::RetentionSelector {
                    ordinal: 0,
                    kind: "entity".to_owned(),
                    target: Some(e2_id),
                    revision: None,
                    digest: None,
                }],
                suppressions: vec![mneme_store::RetentionSuppression {
                    operation_id: op_id,
                    target: e2_id,
                    revision: None,
                    target_kind: "entity".to_owned(),
                    mode: mneme_store::SuppressionMode::Forgotten,
                    content_digest: None,
                    generation: next_gen,
                }],
                locations: Vec::new(),
                retained_metadata: Vec::new(),
            }),
        })
        .map_err(|error| error.to_string())?;

    let after_forget = workspace
        .query_entities(&mneme_store::EntityQuery {
            scope: Some(scope),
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

fn batch_import_and_streaming_blobs() -> Result<(), String> {
    let (temp, mut workspace) = fresh_workspace()?;
    let scope = scope()?;
    let working = workspace
        .root()
        .join(mneme_store::payload::WORKING_DIRECTORY);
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

    let before_seq = workspace
        .current_sequence()
        .map_err(|error| error.to_string())?;
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;

    let mut docs = mneme_doc::Documents::new(&mut workspace);
    let revisions = docs
        .import_working_files(mneme_doc::BatchImportRequest {
            actor: "storage-eval".to_owned(),
            scope: scope.clone(),
            base_revision: base,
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
            policy: mneme_doc::DocumentPolicy::default(),
            render_config: mneme_doc::RenderConfig::default(),
        })
        .map_err(|error| error.to_string())?;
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

    // Stream a source blob from disk using `SourceBlobDraft::from_file_bounded`.
    let external_file = temp.path().join("streamed.txt");
    let streamed_bytes = "Streaming blob line for deterministic verification.\n".repeat(40);
    std::fs::write(&external_file, streamed_bytes.as_bytes()).map_err(|error| error.to_string())?;

    // Reject when file exceeds the declared ceiling.
    if mneme_store::SourceBlobDraft::from_file_bounded(
        &external_file,
        mneme_core::Symbol::from("text/plain"),
        STREAM_BLOB_SMALL_MAX_BYTES,
    )
    .is_ok()
    {
        return Err("from_file_bounded must refuse files exceeding max_bytes".to_owned());
    }

    let streamed_draft = mneme_store::SourceBlobDraft::from_file_bounded(
        &external_file,
        mneme_core::Symbol::from("text/plain"),
        STREAM_BLOB_MAX_BYTES,
    )
    .map_err(|error| error.to_string())?;
    let expected_digest = mneme_core::ContentDigest::of_source_bytes(streamed_bytes.as_bytes());
    if streamed_draft.digest() != expected_digest {
        return Err("streamed blob digest disagreed with in-memory BLAKE3 digest".to_owned());
    }
    let streamed_len = streamed_draft.byte_length();
    let stream_base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    workspace
        .commit(mneme_store::CommitCommand {
            base: stream_base,
            actor: "storage-eval".to_owned(),
            scope: scope.clone(),
            idempotency_key: "streamed-blob-commit".to_owned(),
            records: vec![source_draft(
                RECORD_ID_SEED_A,
                &scope,
                expected_digest,
                streamed_len,
                "text/plain",
            )?],
            source_blobs: vec![streamed_draft],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|error| error.to_string())?;

    let read_streamed = mneme_store::payload::read(workspace.root(), expected_digest)
        .map_err(|error| error.to_string())?;
    if read_streamed != streamed_bytes.as_bytes() {
        return Err("streamed blob committed bytes disagreed with source file".to_owned());
    }
    Ok(())
}

fn count_files_recursive(dir: &std::path::Path) -> Result<usize, String> {
    if !dir.exists() {
        return Ok(0);
    }
    let mut stack = vec![dir.to_path_buf()];
    let mut count = 0_usize;
    while let Some(current) = stack.pop() {
        for entry in std::fs::read_dir(&current).map_err(|error| error.to_string())? {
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
    fn run_registered(suite: &str, relative: &str, runner: super::super::Executor) {
        let root =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/evaluation");
        let fixture = crate::cases::ResolvedFixture {
            entry: crate::cases::FixtureEntry {
                id: suite.replace('/', "-"),
                suite: suite.to_owned(),
                path: relative.to_owned(),
                description: String::new(),
            },
            path: root.join(relative),
        };
        let outcome = runner(&root, &[fixture]).expect("suite executes");
        assert_eq!(
            outcome.status,
            crate::Status::Passed,
            "suite {suite} failed: {:?}",
            outcome.cases
        );
        assert!(!outcome.cases.is_empty(), "suite {suite} ran zero cases");
    }

    #[test]
    fn integrity_suite_passes() {
        run_registered(
            "storage/integrity",
            "storage/integrity.json",
            super::integrity,
        );
    }

    #[test]
    fn compression_suite_passes() {
        run_registered(
            "storage/compression",
            "storage/compression.json",
            super::compression,
        );
    }

    #[test]
    fn projection_suite_passes() {
        run_registered(
            "storage/projection",
            "storage/projection.json",
            super::projection,
        );
    }
}

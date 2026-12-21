//! Derive-the-World Wave 13: Functional Epistemic Memory, Counterfactual
//! Blast-Radius, Vein Platonic Sparks, and Deterministic Tile Workspace Replay
//! Receipts (`derive-world-epistemic-agent-shell`).
//!
//! All receipts are strictly read-only, deterministic, and sealed with
//! canonical lowercase 64-character hex BLAKE3 digests over length-framed
//! canonical fields so downstream Kiln and Animus consumers can independently
//! verify every digest without mutating vault state.

use std::collections::BTreeSet;
use std::fmt;

/// Schema version for head-rev pinned columnar Datalog & `mneme-recall`
/// hybrid index standing projections.
pub const HEAD_REV_STANDING_PROJECTION_SCHEMA: &str = "mneme.head-rev-standing-projection.v1";
/// Schema version for read-only counterfactual blast-radius & Vein Platonic
/// spark epistemic diff receipts consumed by Kiln and Animus.
pub const EPISTEMIC_DIFF_RECEIPT_SCHEMA: &str = "mneme.epistemic-diff-receipt.v1";
/// Schema version for deterministic Tile workspace replay receipts.
pub const TILE_WORKSPACE_REPLAY_RECEIPT_SCHEMA: &str = "tile.workspace-replay-receipt.v1";
/// Pinned Tile canonical lowercase BLAKE3 digest contract revision (`fe95c427`).
pub const TILE_DIGEST_CONTRACT_REV: &str = "fe95c427";
/// Canonical lowercase hex length of a 32-byte BLAKE3 digest.
pub const BLAKE3_HEX_LEN: usize = 64;

/// Domain separation tag for [`HeadRevStandingProjectionV1::projection_digest`].
pub const HEAD_REV_PROJECTION_DOMAIN: &str = "mneme.wave13.head-rev-projection.v1";
/// Domain separation tag for [`CounterfactualBlastRadius::blast_radius_digest`].
pub const COUNTERFACTUAL_BLAST_RADIUS_DOMAIN: &str = "mneme.wave13.counterfactual-blast-radius.v1";
/// Domain separation tag for [`EpistemicDiffReceiptV1::receipt_digest`].
pub const EPISTEMIC_DIFF_DOMAIN: &str = "mneme.wave13.epistemic-diff.v1";
/// Domain separation tag for [`TileWorkspaceReplayReceiptV1::receipt_digest`].
pub const TILE_REPLAY_DOMAIN: &str = "tile.wave13.workspace-replay.v1";

/// Maximum active record IDs accepted in a standing Datalog view projection.
pub const MAX_STANDING_VIEW_RECORDS: usize = 4_096;
/// Maximum active record IDs accepted in a `mneme-recall` hybrid index projection.
pub const MAX_RECALL_INDEX_RECORDS: usize = 4_096;
/// Maximum purged tombstone IDs tracked by a single `mneme-retention` verification receipt.
pub const MAX_PURGED_TOMBSTONES: usize = 4_096;
/// Maximum contracted assertions or impacted decisions in a counterfactual blast radius.
pub const MAX_BLAST_RADIUS_AFFECTED: usize = 2_048;
/// Maximum `why-not` absence witnesses carried on one counterfactual blast radius.
pub const MAX_WHY_NOT_WITNESSES: usize = 512;
/// Maximum epistemic timelapse steps carried on one counterfactual blast radius.
pub const MAX_TIMELAPSE_STEPS: usize = 256;
/// Maximum Vein Platonic sparks exported per epistemic diff receipt.
pub const MAX_PLATONIC_SPARKS: usize = 512;
/// Maximum deterministic Tile resize/frame events bound per replay receipt.
pub const MAX_TILE_RESIZE_EVENTS: usize = 4_096;

/// Returns `true` iff `value` is a canonical lowercase 64-character hex BLAKE3 digest.
#[must_use]
pub fn is_canonical_blake3_hex(value: &str) -> bool {
    value.len() == BLAKE3_HEX_LEN
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Fail-closed error returned while constructing or verifying Wave 13 epistemic
/// standing projections, counterfactual diffs, Platonic spark exports, or Tile
/// workspace replay receipts.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum EpistemicDiffError {
    InvalidSchema {
        expected: &'static str,
        actual: String,
    },
    InvalidDigest {
        field: String,
    },
    InvalidField {
        field: &'static str,
        reason: &'static str,
    },
    BoundExceeded {
        collection: &'static str,
        count: usize,
        max: usize,
    },
    VersionGateMismatch {
        writer_version: u32,
        reader_version: u32,
    },
    HeadRevDrift {
        expected_head_rev: String,
        observed_rev: String,
        component: &'static str,
    },
    PhysicalPurgeUnverified,
    PurgedTombstoneLeak {
        tombstone_id: String,
        leaked_in: &'static str,
    },
    TileContractMismatch {
        expected: &'static str,
        actual: String,
    },
    Dec2026FramingRequired,
    TileDeterminismMismatch {
        first_digest: String,
        replay_digest: String,
    },
    ReceiptDigestMismatch {
        receipt_kind: &'static str,
        expected: String,
        actual: String,
    },
}

impl fmt::Display for EpistemicDiffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSchema { expected, actual } => {
                write!(f, "invalid schema {actual:?}; expected {expected:?}")
            }
            Self::InvalidDigest { field } => write!(
                f,
                "field {field:?} must be a canonical lowercase 64-hex BLAKE3 digest"
            ),
            Self::InvalidField { field, reason } => write!(f, "invalid field {field:?}: {reason}"),
            Self::BoundExceeded {
                collection,
                count,
                max,
            } => write!(f, "{collection} length {count} exceeds bound {max}"),
            Self::VersionGateMismatch {
                writer_version,
                reader_version,
            } => write!(
                f,
                "standing view writer/reader version gate mismatch: writer={writer_version}, reader={reader_version}"
            ),
            Self::HeadRevDrift {
                expected_head_rev,
                observed_rev,
                component,
            } => write!(
                f,
                "head_rev drift in {component}: observed {observed_rev:?} != head_rev {expected_head_rev:?}"
            ),
            Self::PhysicalPurgeUnverified => write!(
                f,
                "mneme-retention physical purge verification is required and must be true"
            ),
            Self::PurgedTombstoneLeak {
                tombstone_id,
                leaked_in,
            } => write!(
                f,
                "purged tombstone {tombstone_id:?} leaked into active {leaked_in}"
            ),
            Self::TileContractMismatch { expected, actual } => write!(
                f,
                "Tile digest contract revision {actual:?} does not match pinned {expected:?}"
            ),
            Self::Dec2026FramingRequired => {
                write!(
                    f,
                    "Tile workspace replay requires DEC 2026 synchronized framing"
                )
            }
            Self::TileDeterminismMismatch {
                first_digest,
                replay_digest,
            } => write!(
                f,
                "Tile deterministic replay diverged: first={first_digest} != replay={replay_digest}"
            ),
            Self::ReceiptDigestMismatch {
                receipt_kind,
                expected,
                actual,
            } => write!(
                f,
                "{receipt_kind} digest mismatch: expected {expected}, observed {actual}"
            ),
        }
    }
}

impl std::error::Error for EpistemicDiffError {}

/// Input used to construct a verified [`HeadRevStandingProjectionV1`].
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeadRevStandingProjectionInput {
    pub vault_scope: String,
    pub head_rev: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_rev: Option<String>,
    pub writer_version: u32,
    pub reader_version: u32,
    pub datalog_view_rev: String,
    pub recall_index_rev: String,
    pub active_standing_view_ids: Vec<String>,
    pub active_recall_index_ids: Vec<String>,
    pub purged_tombstone_ids: Vec<String>,
    pub physical_purge_verified: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub molten_ucan_fence_digest: Option<String>,
}

/// Head-rev pinned standing Datalog view and `mneme-recall` hybrid index
/// projection receipt with `mneme-retention` physical purge verification.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeadRevStandingProjectionV1 {
    pub schema: String,
    pub vault_scope: String,
    pub head_rev: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_rev: Option<String>,
    pub writer_version: u32,
    pub reader_version: u32,
    pub datalog_view_rev: String,
    pub recall_index_rev: String,
    pub active_standing_view_ids: Vec<String>,
    pub active_recall_index_ids: Vec<String>,
    pub purged_tombstone_ids: Vec<String>,
    pub physical_purge_verified: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub molten_ucan_fence_digest: Option<String>,
    pub projection_digest: String,
}

/// One read-only `why-not` Datalog absence explanation witness.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WhyNotAbsenceWitness {
    pub predicate: String,
    pub ground_terms: Vec<String>,
    pub missing_premises: Vec<String>,
    pub undefeated_defeaters: Vec<String>,
}

/// One sampled step of a read-only epistemic timelapse ("belief weather map").
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EpistemicTimelapsePoint {
    pub sequence: u64,
    pub revision_blake3: String,
    pub accepted_count: u64,
    pub disputed_count: u64,
    pub retracted_count: u64,
    pub conflict_count: u64,
}

/// Input used to construct a verified [`CounterfactualBlastRadius`].
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterfactualBlastRadiusInput {
    pub target_assertion_id: String,
    pub contracted_assertion_ids: Vec<String>,
    pub impacted_decision_ids: Vec<String>,
    pub why_not_witnesses: Vec<WhyNotAbsenceWitness>,
    pub timelapse: Vec<EpistemicTimelapsePoint>,
}

/// Read-only counterfactual blast-radius ("Assume False" kernel contraction),
/// `why-not` absence witnesses, and epistemic timelapse summary.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterfactualBlastRadius {
    pub target_assertion_id: String,
    pub contracted_assertion_ids: Vec<String>,
    pub impacted_decision_ids: Vec<String>,
    pub why_not_witnesses: Vec<WhyNotAbsenceWitness>,
    pub timelapse: Vec<EpistemicTimelapsePoint>,
    pub blast_radius_digest: String,
}

/// Classification of a read-only Vein Platonic spark exported for Kiln & Animus.
#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum PlatonicSparkKind {
    SeamCluster,
    TypeShapeCluster,
    ProofTransferGap,
    BugContagionSpark,
    TheoryCodeResonance,
}

impl PlatonicSparkKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SeamCluster => "seam_cluster",
            Self::TypeShapeCluster => "type_shape_cluster",
            Self::ProofTransferGap => "proof_transfer_gap",
            Self::BugContagionSpark => "bug_contagion_spark",
            Self::TheoryCodeResonance => "theory_code_resonance",
        }
    }
}

/// One read-only Vein Platonic spark exported onto an [`EpistemicDiffReceiptV1`].
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlatonicSparkExport {
    pub spark_id: String,
    pub kind: PlatonicSparkKind,
    pub shape_blake3: String,
    pub affected_repos: Vec<String>,
    pub member_symbols: Vec<String>,
    /// Deterministic integer ROI score in basis points (avoids floating-point drift).
    pub roi_score_bps: u32,
    /// Must remain `true`: exported sparks are strictly read-only proposals.
    pub read_only_proposed: bool,
}

/// One deterministic resize & `DEC 2026` synchronized terminal frame event
/// recorded by `tile-sim` / `tile-hermit`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TileResizeEvent {
    pub step: u64,
    pub cols: u16,
    pub rows: u16,
    pub dec_2026_synchronized: bool,
    pub frame_digest_blake3: String,
}

/// Input used to construct a verified [`TileWorkspaceReplayReceiptV1`].
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TileWorkspaceReplayInput {
    pub digest_contract_rev: String,
    pub workspace_id: String,
    pub dec_2026_framing_enforced: bool,
    pub resize_events: Vec<TileResizeEvent>,
    pub first_run_state_digest: String,
    pub replay_run_state_digest: String,
}

/// Deterministic Tile workspace replay receipt binding deterministic resize,
/// `DEC 2026` framing, and the canonical lowercase BLAKE3 digest contract
/// (`fe95c427`).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TileWorkspaceReplayReceiptV1 {
    pub schema: String,
    pub digest_contract_rev: String,
    pub workspace_id: String,
    pub dec_2026_framing_enforced: bool,
    pub resize_events: Vec<TileResizeEvent>,
    pub first_run_state_digest: String,
    pub replay_run_state_digest: String,
    pub receipt_digest: String,
}

/// Content-addressed Wave 13 epistemic diff receipt consumed by Kiln and Animus.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EpistemicDiffReceiptV1 {
    pub schema: String,
    pub head_rev: String,
    pub standing_projection: HeadRevStandingProjectionV1,
    pub blast_radius: CounterfactualBlastRadius,
    pub platonic_sparks: Vec<PlatonicSparkExport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile_replay: Option<TileWorkspaceReplayReceiptV1>,
    pub receipt_digest: String,
}

/// Build and fail-closed verify a [`HeadRevStandingProjectionV1`].
///
/// Canonicalizes active view IDs, recall index IDs, and purged tombstone IDs
/// into sorted deduplicated sets, enforces writer/reader version gates and
/// strict `head_rev` pinning, and rejects any purged tombstone ID that leaks
/// into an active standing Datalog view or `mneme-recall` hybrid index.
pub fn build_head_rev_standing_projection(
    input: &HeadRevStandingProjectionInput,
) -> Result<HeadRevStandingProjectionV1, EpistemicDiffError> {
    let active_standing_view_ids = canonicalize_id_set(
        &input.active_standing_view_ids,
        "active_standing_view_ids",
        MAX_STANDING_VIEW_RECORDS,
    )?;
    let active_recall_index_ids = canonicalize_id_set(
        &input.active_recall_index_ids,
        "active_recall_index_ids",
        MAX_RECALL_INDEX_RECORDS,
    )?;
    let purged_tombstone_ids = canonicalize_id_set(
        &input.purged_tombstone_ids,
        "purged_tombstone_ids",
        MAX_PURGED_TOMBSTONES,
    )?;

    let mut receipt = HeadRevStandingProjectionV1 {
        schema: HEAD_REV_STANDING_PROJECTION_SCHEMA.to_owned(),
        vault_scope: input.vault_scope.trim().to_owned(),
        head_rev: input.head_rev.clone(),
        previous_rev: input.previous_rev.clone(),
        writer_version: input.writer_version,
        reader_version: input.reader_version,
        datalog_view_rev: input.datalog_view_rev.clone(),
        recall_index_rev: input.recall_index_rev.clone(),
        active_standing_view_ids,
        active_recall_index_ids,
        purged_tombstone_ids,
        physical_purge_verified: input.physical_purge_verified,
        molten_ucan_fence_digest: input.molten_ucan_fence_digest.clone(),
        projection_digest: String::new(),
    };
    validate_standing_projection_fields(&receipt)?;
    receipt.projection_digest = compute_standing_projection_digest(&receipt);
    verify_head_rev_standing_projection(&receipt)?;
    Ok(receipt)
}

/// Fail-closed verification of a [`HeadRevStandingProjectionV1`].
pub fn verify_head_rev_standing_projection(
    receipt: &HeadRevStandingProjectionV1,
) -> Result<(), EpistemicDiffError> {
    if receipt.schema != HEAD_REV_STANDING_PROJECTION_SCHEMA {
        return Err(EpistemicDiffError::InvalidSchema {
            expected: HEAD_REV_STANDING_PROJECTION_SCHEMA,
            actual: receipt.schema.clone(),
        });
    }
    validate_standing_projection_fields(receipt)?;
    validate_digest(&receipt.projection_digest, "projection_digest")?;
    let expected = compute_standing_projection_digest(receipt);
    if receipt.projection_digest != expected {
        return Err(EpistemicDiffError::ReceiptDigestMismatch {
            receipt_kind: "head_rev_standing_projection",
            expected,
            actual: receipt.projection_digest.clone(),
        });
    }
    Ok(())
}

/// Build and seal a read-only [`CounterfactualBlastRadius`].
pub fn build_counterfactual_blast_radius(
    input: &CounterfactualBlastRadiusInput,
) -> Result<CounterfactualBlastRadius, EpistemicDiffError> {
    let contracted_assertion_ids = canonicalize_id_set(
        &input.contracted_assertion_ids,
        "contracted_assertion_ids",
        MAX_BLAST_RADIUS_AFFECTED,
    )?;
    let impacted_decision_ids = canonicalize_id_set(
        &input.impacted_decision_ids,
        "impacted_decision_ids",
        MAX_BLAST_RADIUS_AFFECTED,
    )?;
    let mut why_not_witnesses = input.why_not_witnesses.clone();
    why_not_witnesses.sort_by(|a, b| {
        a.predicate
            .cmp(&b.predicate)
            .then_with(|| a.ground_terms.cmp(&b.ground_terms))
    });
    let mut timelapse = input.timelapse.clone();
    timelapse.sort_by_key(|p| p.sequence);

    let mut radius = CounterfactualBlastRadius {
        target_assertion_id: input.target_assertion_id.trim().to_owned(),
        contracted_assertion_ids,
        impacted_decision_ids,
        why_not_witnesses,
        timelapse,
        blast_radius_digest: String::new(),
    };
    validate_blast_radius_fields(&radius)?;
    radius.blast_radius_digest = compute_blast_radius_digest(&radius);
    verify_counterfactual_blast_radius(&radius)?;
    Ok(radius)
}

/// Fail-closed verification of a [`CounterfactualBlastRadius`].
pub fn verify_counterfactual_blast_radius(
    radius: &CounterfactualBlastRadius,
) -> Result<(), EpistemicDiffError> {
    validate_blast_radius_fields(radius)?;
    validate_digest(&radius.blast_radius_digest, "blast_radius_digest")?;
    let expected = compute_blast_radius_digest(radius);
    if radius.blast_radius_digest != expected {
        return Err(EpistemicDiffError::ReceiptDigestMismatch {
            receipt_kind: "counterfactual_blast_radius",
            expected,
            actual: radius.blast_radius_digest.clone(),
        });
    }
    Ok(())
}

/// Build and fail-closed verify a [`TileWorkspaceReplayReceiptV1`].
pub fn build_tile_workspace_replay_receipt(
    input: &TileWorkspaceReplayInput,
) -> Result<TileWorkspaceReplayReceiptV1, EpistemicDiffError> {
    let mut receipt = TileWorkspaceReplayReceiptV1 {
        schema: TILE_WORKSPACE_REPLAY_RECEIPT_SCHEMA.to_owned(),
        digest_contract_rev: input.digest_contract_rev.trim().to_owned(),
        workspace_id: input.workspace_id.trim().to_owned(),
        dec_2026_framing_enforced: input.dec_2026_framing_enforced,
        resize_events: input.resize_events.clone(),
        first_run_state_digest: input.first_run_state_digest.clone(),
        replay_run_state_digest: input.replay_run_state_digest.clone(),
        receipt_digest: String::new(),
    };
    validate_tile_replay_fields(&receipt)?;
    receipt.receipt_digest = compute_tile_replay_digest(&receipt);
    verify_tile_workspace_replay_receipt(&receipt)?;
    Ok(receipt)
}

/// Fail-closed verification of a [`TileWorkspaceReplayReceiptV1`].
pub fn verify_tile_workspace_replay_receipt(
    receipt: &TileWorkspaceReplayReceiptV1,
) -> Result<(), EpistemicDiffError> {
    if receipt.schema != TILE_WORKSPACE_REPLAY_RECEIPT_SCHEMA {
        return Err(EpistemicDiffError::InvalidSchema {
            expected: TILE_WORKSPACE_REPLAY_RECEIPT_SCHEMA,
            actual: receipt.schema.clone(),
        });
    }
    validate_tile_replay_fields(receipt)?;
    validate_digest(&receipt.receipt_digest, "tile_replay.receipt_digest")?;
    let expected = compute_tile_replay_digest(receipt);
    if receipt.receipt_digest != expected {
        return Err(EpistemicDiffError::ReceiptDigestMismatch {
            receipt_kind: "tile_workspace_replay",
            expected,
            actual: receipt.receipt_digest.clone(),
        });
    }
    Ok(())
}

/// Export a sealed, content-addressed [`EpistemicDiffReceiptV1`] combining a
/// head-rev pinned standing projection, read-only counterfactual blast radius,
/// Vein Platonic sparks, and optional deterministic Tile workspace replay receipt.
pub fn export_epistemic_diff_receipt(
    standing_projection: HeadRevStandingProjectionV1,
    blast_radius: CounterfactualBlastRadius,
    mut platonic_sparks: Vec<PlatonicSparkExport>,
    tile_replay: Option<TileWorkspaceReplayReceiptV1>,
) -> Result<EpistemicDiffReceiptV1, EpistemicDiffError> {
    verify_head_rev_standing_projection(&standing_projection)?;
    verify_counterfactual_blast_radius(&blast_radius)?;
    if let Some(tile) = &tile_replay {
        verify_tile_workspace_replay_receipt(tile)?;
    }

    if platonic_sparks.len() > MAX_PLATONIC_SPARKS {
        return Err(EpistemicDiffError::BoundExceeded {
            collection: "platonic_sparks",
            count: platonic_sparks.len(),
            max: MAX_PLATONIC_SPARKS,
        });
    }
    for spark in &mut platonic_sparks {
        spark.affected_repos = canonicalize_id_set(&spark.affected_repos, "affected_repos", 256)?;
        spark.member_symbols = canonicalize_id_set(&spark.member_symbols, "member_symbols", 512)?;
    }
    platonic_sparks.sort_by(|a, b| {
        a.spark_id
            .cmp(&b.spark_id)
            .then_with(|| a.shape_blake3.cmp(&b.shape_blake3))
    });

    let mut receipt = EpistemicDiffReceiptV1 {
        schema: EPISTEMIC_DIFF_RECEIPT_SCHEMA.to_owned(),
        head_rev: standing_projection.head_rev.clone(),
        standing_projection,
        blast_radius,
        platonic_sparks,
        tile_replay,
        receipt_digest: String::new(),
    };
    validate_platonic_sparks(&receipt.platonic_sparks)?;
    receipt.receipt_digest = compute_epistemic_diff_digest(&receipt);
    verify_epistemic_diff_receipt(&receipt)?;
    Ok(receipt)
}

/// Fail-closed verification of a complete [`EpistemicDiffReceiptV1`].
pub fn verify_epistemic_diff_receipt(
    receipt: &EpistemicDiffReceiptV1,
) -> Result<(), EpistemicDiffError> {
    if receipt.schema != EPISTEMIC_DIFF_RECEIPT_SCHEMA {
        return Err(EpistemicDiffError::InvalidSchema {
            expected: EPISTEMIC_DIFF_RECEIPT_SCHEMA,
            actual: receipt.schema.clone(),
        });
    }
    validate_digest(&receipt.head_rev, "head_rev")?;
    verify_head_rev_standing_projection(&receipt.standing_projection)?;
    if receipt.head_rev != receipt.standing_projection.head_rev {
        return Err(EpistemicDiffError::HeadRevDrift {
            expected_head_rev: receipt.head_rev.clone(),
            observed_rev: receipt.standing_projection.head_rev.clone(),
            component: "standing_projection",
        });
    }
    verify_counterfactual_blast_radius(&receipt.blast_radius)?;
    validate_platonic_sparks(&receipt.platonic_sparks)?;
    if let Some(tile) = &receipt.tile_replay {
        verify_tile_workspace_replay_receipt(tile)?;
    }
    validate_digest(&receipt.receipt_digest, "receipt_digest")?;
    let expected = compute_epistemic_diff_digest(receipt);
    if receipt.receipt_digest != expected {
        return Err(EpistemicDiffError::ReceiptDigestMismatch {
            receipt_kind: "epistemic_diff_receipt",
            expected,
            actual: receipt.receipt_digest.clone(),
        });
    }
    Ok(())
}

fn validate_standing_projection_fields(
    receipt: &HeadRevStandingProjectionV1,
) -> Result<(), EpistemicDiffError> {
    if receipt.vault_scope.trim().is_empty() {
        return Err(EpistemicDiffError::InvalidField {
            field: "vault_scope",
            reason: "must not be empty",
        });
    }
    validate_digest(&receipt.head_rev, "head_rev")?;
    if let Some(prev) = receipt.previous_rev.as_deref() {
        validate_digest(prev, "previous_rev")?;
    }
    validate_digest(&receipt.datalog_view_rev, "datalog_view_rev")?;
    validate_digest(&receipt.recall_index_rev, "recall_index_rev")?;
    if let Some(fence) = receipt.molten_ucan_fence_digest.as_deref() {
        validate_digest(fence, "molten_ucan_fence_digest")?;
    }
    if receipt.writer_version == 0 || receipt.writer_version != receipt.reader_version {
        return Err(EpistemicDiffError::VersionGateMismatch {
            writer_version: receipt.writer_version,
            reader_version: receipt.reader_version,
        });
    }
    if receipt.datalog_view_rev != receipt.head_rev {
        return Err(EpistemicDiffError::HeadRevDrift {
            expected_head_rev: receipt.head_rev.clone(),
            observed_rev: receipt.datalog_view_rev.clone(),
            component: "mneme_datalog_standing_view",
        });
    }
    if receipt.recall_index_rev != receipt.head_rev {
        return Err(EpistemicDiffError::HeadRevDrift {
            expected_head_rev: receipt.head_rev.clone(),
            observed_rev: receipt.recall_index_rev.clone(),
            component: "mneme_recall_hybrid_index",
        });
    }
    if !receipt.physical_purge_verified {
        return Err(EpistemicDiffError::PhysicalPurgeUnverified);
    }

    check_bound(
        "active_standing_view_ids",
        receipt.active_standing_view_ids.len(),
        MAX_STANDING_VIEW_RECORDS,
    )?;
    check_bound(
        "active_recall_index_ids",
        receipt.active_recall_index_ids.len(),
        MAX_RECALL_INDEX_RECORDS,
    )?;
    check_bound(
        "purged_tombstone_ids",
        receipt.purged_tombstone_ids.len(),
        MAX_PURGED_TOMBSTONES,
    )?;

    let purged: BTreeSet<&str> = receipt
        .purged_tombstone_ids
        .iter()
        .map(String::as_str)
        .collect();
    for id in &receipt.active_standing_view_ids {
        if id.trim().is_empty() {
            return Err(EpistemicDiffError::InvalidField {
                field: "active_standing_view_ids",
                reason: "entries must not be empty",
            });
        }
        if purged.contains(id.as_str()) {
            return Err(EpistemicDiffError::PurgedTombstoneLeak {
                tombstone_id: id.clone(),
                leaked_in: "standing_datalog_view",
            });
        }
    }
    for id in &receipt.active_recall_index_ids {
        if id.trim().is_empty() {
            return Err(EpistemicDiffError::InvalidField {
                field: "active_recall_index_ids",
                reason: "entries must not be empty",
            });
        }
        if purged.contains(id.as_str()) {
            return Err(EpistemicDiffError::PurgedTombstoneLeak {
                tombstone_id: id.clone(),
                leaked_in: "recall_hybrid_index",
            });
        }
    }
    for id in &receipt.purged_tombstone_ids {
        if id.trim().is_empty() {
            return Err(EpistemicDiffError::InvalidField {
                field: "purged_tombstone_ids",
                reason: "entries must not be empty",
            });
        }
    }
    Ok(())
}

fn validate_blast_radius_fields(
    radius: &CounterfactualBlastRadius,
) -> Result<(), EpistemicDiffError> {
    if radius.target_assertion_id.trim().is_empty() {
        return Err(EpistemicDiffError::InvalidField {
            field: "target_assertion_id",
            reason: "must not be empty",
        });
    }
    check_bound(
        "contracted_assertion_ids",
        radius.contracted_assertion_ids.len(),
        MAX_BLAST_RADIUS_AFFECTED,
    )?;
    check_bound(
        "impacted_decision_ids",
        radius.impacted_decision_ids.len(),
        MAX_BLAST_RADIUS_AFFECTED,
    )?;
    check_bound(
        "why_not_witnesses",
        radius.why_not_witnesses.len(),
        MAX_WHY_NOT_WITNESSES,
    )?;
    check_bound("timelapse", radius.timelapse.len(), MAX_TIMELAPSE_STEPS)?;
    for witness in &radius.why_not_witnesses {
        if witness.predicate.trim().is_empty() {
            return Err(EpistemicDiffError::InvalidField {
                field: "why_not_witness.predicate",
                reason: "must not be empty",
            });
        }
    }
    let mut prev_seq: Option<u64> = None;
    for point in &radius.timelapse {
        validate_digest(&point.revision_blake3, "timelapse.revision_blake3")?;
        if let Some(prev) = prev_seq
            && point.sequence <= prev
        {
            return Err(EpistemicDiffError::InvalidField {
                field: "timelapse.sequence",
                reason: "must be strictly increasing",
            });
        }
        prev_seq = Some(point.sequence);
    }
    Ok(())
}

fn validate_platonic_sparks(sparks: &[PlatonicSparkExport]) -> Result<(), EpistemicDiffError> {
    check_bound("platonic_sparks", sparks.len(), MAX_PLATONIC_SPARKS)?;
    for spark in sparks {
        if spark.spark_id.trim().is_empty() {
            return Err(EpistemicDiffError::InvalidField {
                field: "platonic_spark.spark_id",
                reason: "must not be empty",
            });
        }
        validate_digest(&spark.shape_blake3, "platonic_spark.shape_blake3")?;
        if !spark.read_only_proposed {
            return Err(EpistemicDiffError::InvalidField {
                field: "platonic_spark.read_only_proposed",
                reason: "exported Platonic sparks must remain strictly read-only proposed",
            });
        }
    }
    Ok(())
}

fn validate_tile_replay_fields(
    receipt: &TileWorkspaceReplayReceiptV1,
) -> Result<(), EpistemicDiffError> {
    if receipt.digest_contract_rev != TILE_DIGEST_CONTRACT_REV {
        return Err(EpistemicDiffError::TileContractMismatch {
            expected: TILE_DIGEST_CONTRACT_REV,
            actual: receipt.digest_contract_rev.clone(),
        });
    }
    if receipt.workspace_id.trim().is_empty() {
        return Err(EpistemicDiffError::InvalidField {
            field: "tile_replay.workspace_id",
            reason: "must not be empty",
        });
    }
    if !receipt.dec_2026_framing_enforced {
        return Err(EpistemicDiffError::Dec2026FramingRequired);
    }
    check_bound(
        "tile_replay.resize_events",
        receipt.resize_events.len(),
        MAX_TILE_RESIZE_EVENTS,
    )?;
    if receipt.resize_events.is_empty() {
        return Err(EpistemicDiffError::InvalidField {
            field: "tile_replay.resize_events",
            reason: "must contain at least one resize/frame event",
        });
    }
    let mut prev_step: Option<u64> = None;
    for event in &receipt.resize_events {
        if event.cols == 0 || event.rows == 0 {
            return Err(EpistemicDiffError::InvalidField {
                field: "tile_replay.resize_event.dimensions",
                reason: "cols and rows must be > 0",
            });
        }
        if !event.dec_2026_synchronized {
            return Err(EpistemicDiffError::Dec2026FramingRequired);
        }
        validate_digest(
            &event.frame_digest_blake3,
            "tile_replay.resize_event.frame_digest_blake3",
        )?;
        if let Some(prev) = prev_step
            && event.step <= prev
        {
            return Err(EpistemicDiffError::InvalidField {
                field: "tile_replay.resize_event.step",
                reason: "steps must be strictly increasing",
            });
        }
        prev_step = Some(event.step);
    }
    validate_digest(
        &receipt.first_run_state_digest,
        "tile_replay.first_run_state_digest",
    )?;
    validate_digest(
        &receipt.replay_run_state_digest,
        "tile_replay.replay_run_state_digest",
    )?;
    if receipt.first_run_state_digest != receipt.replay_run_state_digest {
        return Err(EpistemicDiffError::TileDeterminismMismatch {
            first_digest: receipt.first_run_state_digest.clone(),
            replay_digest: receipt.replay_run_state_digest.clone(),
        });
    }
    Ok(())
}

fn canonicalize_id_set(
    ids: &[String],
    collection: &'static str,
    max: usize,
) -> Result<Vec<String>, EpistemicDiffError> {
    check_bound(collection, ids.len(), max)?;
    let mut set = BTreeSet::new();
    for raw in ids {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(EpistemicDiffError::InvalidField {
                field: collection,
                reason: "entries must not be empty",
            });
        }
        set.insert(trimmed.to_owned());
    }
    Ok(set.into_iter().collect())
}

fn check_bound(
    collection: &'static str,
    count: usize,
    max: usize,
) -> Result<(), EpistemicDiffError> {
    if count > max {
        return Err(EpistemicDiffError::BoundExceeded {
            collection,
            count,
            max,
        });
    }
    Ok(())
}

fn validate_digest(value: &str, field: &str) -> Result<(), EpistemicDiffError> {
    if !is_canonical_blake3_hex(value) {
        return Err(EpistemicDiffError::InvalidDigest {
            field: field.to_owned(),
        });
    }
    Ok(())
}

fn usize_to_u64(value: usize) -> u64 {
    const { assert!(usize::BITS <= u64::BITS) };
    let mut bytes = [0u8; 8];
    for (dst, src) in bytes.iter_mut().zip(value.to_le_bytes()) {
        *dst = src;
    }
    u64::from_le_bytes(bytes)
}

fn push_framed(buf: &mut Vec<u8>, bytes: &[u8]) {
    let len = usize_to_u64(bytes.len());
    buf.extend_from_slice(&len.to_be_bytes());
    buf.extend_from_slice(bytes);
}

fn push_field(buf: &mut Vec<u8>, label: &str, value: &[u8]) {
    push_framed(buf, label.as_bytes());
    push_framed(buf, value);
}

fn push_str_slice(buf: &mut Vec<u8>, label: &str, values: &[String]) {
    let count = usize_to_u64(values.len());
    push_field(buf, label, &count.to_be_bytes());
    for item in values {
        push_framed(buf, item.as_bytes());
    }
}

fn blake3_hex(bytes: &[u8]) -> String {
    mneme_core::ContentDigest::of_source_bytes_with(bytes, mneme_core::HashAlgorithm::Blake3)
        .to_hex()
}

fn compute_standing_projection_digest(receipt: &HeadRevStandingProjectionV1) -> String {
    let mut buf = Vec::new();
    push_framed(&mut buf, HEAD_REV_PROJECTION_DOMAIN.as_bytes());
    push_field(&mut buf, "schema", receipt.schema.as_bytes());
    push_field(&mut buf, "vault_scope", receipt.vault_scope.as_bytes());
    push_field(&mut buf, "head_rev", receipt.head_rev.as_bytes());
    push_field(
        &mut buf,
        "previous_rev",
        receipt.previous_rev.as_deref().unwrap_or("").as_bytes(),
    );
    push_field(
        &mut buf,
        "writer_version",
        &receipt.writer_version.to_be_bytes(),
    );
    push_field(
        &mut buf,
        "reader_version",
        &receipt.reader_version.to_be_bytes(),
    );
    push_field(
        &mut buf,
        "datalog_view_rev",
        receipt.datalog_view_rev.as_bytes(),
    );
    push_field(
        &mut buf,
        "recall_index_rev",
        receipt.recall_index_rev.as_bytes(),
    );
    push_str_slice(
        &mut buf,
        "active_standing_view_ids",
        &receipt.active_standing_view_ids,
    );
    push_str_slice(
        &mut buf,
        "active_recall_index_ids",
        &receipt.active_recall_index_ids,
    );
    push_str_slice(
        &mut buf,
        "purged_tombstone_ids",
        &receipt.purged_tombstone_ids,
    );
    push_field(
        &mut buf,
        "physical_purge_verified",
        &[u8::from(receipt.physical_purge_verified)],
    );
    push_field(
        &mut buf,
        "molten_ucan_fence_digest",
        receipt
            .molten_ucan_fence_digest
            .as_deref()
            .unwrap_or("")
            .as_bytes(),
    );
    blake3_hex(&buf)
}

fn compute_blast_radius_digest(radius: &CounterfactualBlastRadius) -> String {
    let mut buf = Vec::new();
    push_framed(&mut buf, COUNTERFACTUAL_BLAST_RADIUS_DOMAIN.as_bytes());
    push_field(
        &mut buf,
        "target_assertion_id",
        radius.target_assertion_id.as_bytes(),
    );
    push_str_slice(
        &mut buf,
        "contracted_assertion_ids",
        &radius.contracted_assertion_ids,
    );
    push_str_slice(
        &mut buf,
        "impacted_decision_ids",
        &radius.impacted_decision_ids,
    );
    let wn_count = usize_to_u64(radius.why_not_witnesses.len());
    push_field(&mut buf, "why_not_witnesses", &wn_count.to_be_bytes());
    for w in &radius.why_not_witnesses {
        push_field(&mut buf, "predicate", w.predicate.as_bytes());
        push_str_slice(&mut buf, "ground_terms", &w.ground_terms);
        push_str_slice(&mut buf, "missing_premises", &w.missing_premises);
        push_str_slice(&mut buf, "undefeated_defeaters", &w.undefeated_defeaters);
    }
    let tl_count = usize_to_u64(radius.timelapse.len());
    push_field(&mut buf, "timelapse", &tl_count.to_be_bytes());
    for point in &radius.timelapse {
        push_field(&mut buf, "sequence", &point.sequence.to_be_bytes());
        push_field(
            &mut buf,
            "revision_blake3",
            point.revision_blake3.as_bytes(),
        );
        push_field(
            &mut buf,
            "accepted_count",
            &point.accepted_count.to_be_bytes(),
        );
        push_field(
            &mut buf,
            "disputed_count",
            &point.disputed_count.to_be_bytes(),
        );
        push_field(
            &mut buf,
            "retracted_count",
            &point.retracted_count.to_be_bytes(),
        );
        push_field(
            &mut buf,
            "conflict_count",
            &point.conflict_count.to_be_bytes(),
        );
    }
    blake3_hex(&buf)
}

fn compute_tile_replay_digest(receipt: &TileWorkspaceReplayReceiptV1) -> String {
    let mut buf = Vec::new();
    push_framed(&mut buf, TILE_REPLAY_DOMAIN.as_bytes());
    push_field(&mut buf, "schema", receipt.schema.as_bytes());
    push_field(
        &mut buf,
        "digest_contract_rev",
        receipt.digest_contract_rev.as_bytes(),
    );
    push_field(&mut buf, "workspace_id", receipt.workspace_id.as_bytes());
    push_field(
        &mut buf,
        "dec_2026_framing_enforced",
        &[u8::from(receipt.dec_2026_framing_enforced)],
    );
    let count = usize_to_u64(receipt.resize_events.len());
    push_field(&mut buf, "resize_events", &count.to_be_bytes());
    for event in &receipt.resize_events {
        push_field(&mut buf, "step", &event.step.to_be_bytes());
        push_field(&mut buf, "cols", &event.cols.to_be_bytes());
        push_field(&mut buf, "rows", &event.rows.to_be_bytes());
        push_field(
            &mut buf,
            "dec_2026_synchronized",
            &[u8::from(event.dec_2026_synchronized)],
        );
        push_field(
            &mut buf,
            "frame_digest_blake3",
            event.frame_digest_blake3.as_bytes(),
        );
    }
    push_field(
        &mut buf,
        "first_run_state_digest",
        receipt.first_run_state_digest.as_bytes(),
    );
    push_field(
        &mut buf,
        "replay_run_state_digest",
        receipt.replay_run_state_digest.as_bytes(),
    );
    blake3_hex(&buf)
}

fn compute_epistemic_diff_digest(receipt: &EpistemicDiffReceiptV1) -> String {
    let mut buf = Vec::new();
    push_framed(&mut buf, EPISTEMIC_DIFF_DOMAIN.as_bytes());
    push_field(&mut buf, "schema", receipt.schema.as_bytes());
    push_field(&mut buf, "head_rev", receipt.head_rev.as_bytes());
    push_field(
        &mut buf,
        "standing_projection_digest",
        receipt.standing_projection.projection_digest.as_bytes(),
    );
    push_field(
        &mut buf,
        "blast_radius_digest",
        receipt.blast_radius.blast_radius_digest.as_bytes(),
    );
    let spark_count = usize_to_u64(receipt.platonic_sparks.len());
    push_field(&mut buf, "platonic_sparks", &spark_count.to_be_bytes());
    for spark in &receipt.platonic_sparks {
        push_field(&mut buf, "spark_id", spark.spark_id.as_bytes());
        push_field(&mut buf, "kind", spark.kind.as_str().as_bytes());
        push_field(&mut buf, "shape_blake3", spark.shape_blake3.as_bytes());
        push_str_slice(&mut buf, "affected_repos", &spark.affected_repos);
        push_str_slice(&mut buf, "member_symbols", &spark.member_symbols);
        push_field(
            &mut buf,
            "roi_score_bps",
            &spark.roi_score_bps.to_be_bytes(),
        );
        push_field(
            &mut buf,
            "read_only_proposed",
            &[u8::from(spark.read_only_proposed)],
        );
    }
    push_field(
        &mut buf,
        "tile_replay_digest",
        receipt
            .tile_replay
            .as_ref()
            .map_or("", |t| t.receipt_digest.as_str())
            .as_bytes(),
    );
    blake3_hex(&buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(ch: char) -> String {
        ch.to_string().repeat(BLAKE3_HEX_LEN)
    }

    fn sample_standing_input(
        head_rev: &str,
        prev_rev: Option<String>,
    ) -> HeadRevStandingProjectionInput {
        HeadRevStandingProjectionInput {
            vault_scope: "workspace:onix".to_owned(),
            head_rev: head_rev.to_owned(),
            previous_rev: prev_rev,
            writer_version: 2,
            reader_version: 2,
            datalog_view_rev: head_rev.to_owned(),
            recall_index_rev: head_rev.to_owned(),
            active_standing_view_ids: vec!["rec-b".to_owned(), "rec-a".to_owned()],
            active_recall_index_ids: vec!["rec-c".to_owned(), "rec-a".to_owned()],
            purged_tombstone_ids: vec!["tomb-old-1".to_owned(), "tomb-old-2".to_owned()],
            physical_purge_verified: true,
            molten_ucan_fence_digest: Some(hex('9')),
        }
    }

    fn sample_blast_radius(
        head_rev: &str,
        prev_rev: &str,
    ) -> Result<CounterfactualBlastRadius, EpistemicDiffError> {
        build_counterfactual_blast_radius(&CounterfactualBlastRadiusInput {
            target_assertion_id: "assert-kernel-1".to_owned(),
            contracted_assertion_ids: vec![
                "assert-derived-2".to_owned(),
                "assert-derived-1".to_owned(),
            ],
            impacted_decision_ids: vec!["dec-gate-1".to_owned()],
            why_not_witnesses: vec![WhyNotAbsenceWitness {
                predicate: "admissible_turn".to_owned(),
                ground_terms: vec!["turn-7".to_owned()],
                missing_premises: vec!["op_brake_verified(turn-7)".to_owned()],
                undefeated_defeaters: vec!["stale_skill_cache(skill-4)".to_owned()],
            }],
            timelapse: vec![
                EpistemicTimelapsePoint {
                    sequence: 1,
                    revision_blake3: prev_rev.to_owned(),
                    accepted_count: 10,
                    disputed_count: 1,
                    retracted_count: 0,
                    conflict_count: 0,
                },
                EpistemicTimelapsePoint {
                    sequence: 2,
                    revision_blake3: head_rev.to_owned(),
                    accepted_count: 12,
                    disputed_count: 0,
                    retracted_count: 1,
                    conflict_count: 0,
                },
            ],
        })
    }

    fn sample_tile_replay() -> Result<TileWorkspaceReplayReceiptV1, EpistemicDiffError> {
        build_tile_workspace_replay_receipt(&TileWorkspaceReplayInput {
            digest_contract_rev: TILE_DIGEST_CONTRACT_REV.to_owned(),
            workspace_id: "tile-ws-01".to_owned(),
            dec_2026_framing_enforced: true,
            resize_events: vec![
                TileResizeEvent {
                    step: 1,
                    cols: 120,
                    rows: 40,
                    dec_2026_synchronized: true,
                    frame_digest_blake3: hex('3'),
                },
                TileResizeEvent {
                    step: 2,
                    cols: 160,
                    rows: 48,
                    dec_2026_synchronized: true,
                    frame_digest_blake3: hex('4'),
                },
            ],
            first_run_state_digest: hex('5'),
            replay_run_state_digest: hex('5'),
        })
    }

    #[test]
    fn standing_projection_epistemic_diff_and_tile_replay_roundtrip()
    -> Result<(), EpistemicDiffError> {
        let rev_r1 = hex('1');
        let rev_r2 = hex('2');

        let standing = build_head_rev_standing_projection(&sample_standing_input(
            &rev_r2,
            Some(rev_r1.clone()),
        ))?;
        assert_eq!(standing.active_standing_view_ids, vec!["rec-a", "rec-b"]);
        assert_eq!(standing.active_recall_index_ids, vec!["rec-a", "rec-c"]);
        assert!(is_canonical_blake3_hex(&standing.projection_digest));

        let radius = sample_blast_radius(&rev_r2, &rev_r1)?;
        assert!(is_canonical_blake3_hex(&radius.blast_radius_digest));

        let tile = sample_tile_replay()?;
        assert!(is_canonical_blake3_hex(&tile.receipt_digest));

        let sparks = vec![PlatonicSparkExport {
            spark_id: "spark-seam-01".to_owned(),
            kind: PlatonicSparkKind::SeamCluster,
            shape_blake3: hex('e'),
            affected_repos: vec!["mneme".to_owned(), "kiln".to_owned()],
            member_symbols: vec!["verify_receipt".to_owned(), "check_digest".to_owned()],
            roi_score_bps: 8_750,
            read_only_proposed: true,
        }];

        let receipt = export_epistemic_diff_receipt(standing, radius, sparks, Some(tile))?;
        assert!(is_canonical_blake3_hex(&receipt.receipt_digest));
        verify_epistemic_diff_receipt(&receipt)?;

        let json =
            serde_json::to_string(&receipt).map_err(|_| EpistemicDiffError::InvalidField {
                field: "json",
                reason: "serialize failed",
            })?;
        let decoded: EpistemicDiffReceiptV1 =
            serde_json::from_str(&json).map_err(|_| EpistemicDiffError::InvalidField {
                field: "json",
                reason: "deserialize failed",
            })?;
        assert_eq!(decoded, receipt);
        verify_epistemic_diff_receipt(&decoded)?;
        Ok(())
    }

    #[test]
    fn purged_tombstone_leak_fails_closed_in_standing_view_and_recall_index() {
        let rev = hex('a');
        let mut leak_standing = sample_standing_input(&rev, None);
        leak_standing
            .active_standing_view_ids
            .push("tomb-old-1".to_owned());
        assert_eq!(
            build_head_rev_standing_projection(&leak_standing),
            Err(EpistemicDiffError::PurgedTombstoneLeak {
                tombstone_id: "tomb-old-1".to_owned(),
                leaked_in: "standing_datalog_view",
            })
        );

        let mut leak_recall = sample_standing_input(&rev, None);
        leak_recall
            .active_recall_index_ids
            .push("tomb-old-2".to_owned());
        assert_eq!(
            build_head_rev_standing_projection(&leak_recall),
            Err(EpistemicDiffError::PurgedTombstoneLeak {
                tombstone_id: "tomb-old-2".to_owned(),
                leaked_in: "recall_hybrid_index",
            })
        );
    }

    #[test]
    fn head_rev_drift_version_gate_and_unverified_purge_fail_closed() {
        let rev_r1 = hex('1');
        let rev_r2 = hex('2');

        let mut drifted_datalog = sample_standing_input(&rev_r2, Some(rev_r1.clone()));
        drifted_datalog.datalog_view_rev = rev_r1.clone();
        assert_eq!(
            build_head_rev_standing_projection(&drifted_datalog),
            Err(EpistemicDiffError::HeadRevDrift {
                expected_head_rev: rev_r2.clone(),
                observed_rev: rev_r1.clone(),
                component: "mneme_datalog_standing_view",
            })
        );

        let mut drifted_recall = sample_standing_input(&rev_r2, Some(rev_r1.clone()));
        drifted_recall.recall_index_rev = rev_r1.clone();
        assert_eq!(
            build_head_rev_standing_projection(&drifted_recall),
            Err(EpistemicDiffError::HeadRevDrift {
                expected_head_rev: rev_r2.clone(),
                observed_rev: rev_r1,
                component: "mneme_recall_hybrid_index",
            })
        );

        let mut bad_version = sample_standing_input(&rev_r2, None);
        bad_version.reader_version = 1;
        assert_eq!(
            build_head_rev_standing_projection(&bad_version),
            Err(EpistemicDiffError::VersionGateMismatch {
                writer_version: 2,
                reader_version: 1,
            })
        );

        let mut unverified_purge = sample_standing_input(&rev_r2, None);
        unverified_purge.physical_purge_verified = false;
        assert_eq!(
            build_head_rev_standing_projection(&unverified_purge),
            Err(EpistemicDiffError::PhysicalPurgeUnverified)
        );
    }

    #[test]
    fn tile_replay_enforces_contract_rev_dec_2026_and_determinism() {
        let bad_contract = TileWorkspaceReplayInput {
            digest_contract_rev: "deadbeef".to_owned(),
            workspace_id: "tile-ws-01".to_owned(),
            dec_2026_framing_enforced: true,
            resize_events: vec![TileResizeEvent {
                step: 1,
                cols: 80,
                rows: 24,
                dec_2026_synchronized: true,
                frame_digest_blake3: hex('1'),
            }],
            first_run_state_digest: hex('2'),
            replay_run_state_digest: hex('2'),
        };
        assert_eq!(
            build_tile_workspace_replay_receipt(&bad_contract),
            Err(EpistemicDiffError::TileContractMismatch {
                expected: TILE_DIGEST_CONTRACT_REV,
                actual: "deadbeef".to_owned(),
            })
        );

        let no_dec_2026 = TileWorkspaceReplayInput {
            digest_contract_rev: TILE_DIGEST_CONTRACT_REV.to_owned(),
            dec_2026_framing_enforced: false,
            ..bad_contract.clone()
        };
        assert_eq!(
            build_tile_workspace_replay_receipt(&no_dec_2026),
            Err(EpistemicDiffError::Dec2026FramingRequired)
        );

        let diverged = TileWorkspaceReplayInput {
            digest_contract_rev: TILE_DIGEST_CONTRACT_REV.to_owned(),
            dec_2026_framing_enforced: true,
            first_run_state_digest: hex('2'),
            replay_run_state_digest: hex('f'),
            ..bad_contract
        };
        assert_eq!(
            build_tile_workspace_replay_receipt(&diverged),
            Err(EpistemicDiffError::TileDeterminismMismatch {
                first_digest: hex('2'),
                replay_digest: hex('f'),
            })
        );
    }

    #[test]
    fn tampered_receipt_digest_and_non_read_only_spark_fail_closed()
    -> Result<(), EpistemicDiffError> {
        let rev_r1 = hex('1');
        let rev_r2 = hex('2');
        let standing = build_head_rev_standing_projection(&sample_standing_input(
            &rev_r2,
            Some(rev_r1.clone()),
        ))?;
        let radius = sample_blast_radius(&rev_r2, &rev_r1)?;

        let mut promoted_spark = vec![PlatonicSparkExport {
            spark_id: "spark-bad".to_owned(),
            kind: PlatonicSparkKind::BugContagionSpark,
            shape_blake3: hex('7'),
            affected_repos: vec!["mneme".to_owned()],
            member_symbols: vec!["foo".to_owned()],
            roi_score_bps: 500,
            read_only_proposed: false,
        }];
        assert!(matches!(
            export_epistemic_diff_receipt(
                standing.clone(),
                radius.clone(),
                promoted_spark.clone(),
                None
            ),
            Err(EpistemicDiffError::InvalidField {
                field: "platonic_spark.read_only_proposed",
                ..
            })
        ));

        if let Some(spark) = promoted_spark.first_mut() {
            spark.read_only_proposed = true;
        }
        let mut receipt = export_epistemic_diff_receipt(standing, radius, promoted_spark, None)?;
        receipt.receipt_digest = hex('f');
        assert!(matches!(
            verify_epistemic_diff_receipt(&receipt),
            Err(EpistemicDiffError::ReceiptDigestMismatch {
                receipt_kind: "epistemic_diff_receipt",
                ..
            })
        ));

        let mut upper = receipt;
        upper.head_rev = "A".repeat(BLAKE3_HEX_LEN);
        assert!(matches!(
            verify_epistemic_diff_receipt(&upper),
            Err(EpistemicDiffError::InvalidDigest { .. })
        ));
        Ok(())
    }
}

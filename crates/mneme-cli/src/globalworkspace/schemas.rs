//! Schema identifiers and engineering markers for the Global-Workspace ports.

/// Schema identifier for bounded Global-Workspace read bundles.
pub const GLOBAL_WORKSPACE_BUNDLE_SCHEMA: &str = "mneme.global-workspace-bundle.v1";

/// Schema identifier for provisional consolidation submission receipts.
pub const PROVISIONAL_PROPOSAL_RECEIPT_SCHEMA: &str = "mneme.provisional-consolidation-receipt.v1";

/// Schema identifier for the retained canonical provenance source blob.
pub const PROVISIONAL_SOURCE_SCHEMA: &str = "mneme.provisional-consolidation-source.v1";

/// Schema identifier for consolidation review (`validate` / `promote` / `reject`) receipts.
pub const CONSOLIDATION_REVIEW_RECEIPT_SCHEMA: &str = "mneme.consolidation-review-receipt.v1";

/// Explicit engineering non-claims marker emitted in every workspace bundle.
pub const NON_CLAIMS_STATEMENT: &str =
    "durable_external_memory_and_truth_maintenance_only_no_sentience_claims";

/// Default assertion predicate for provisional consolidation claims.
pub const DEFAULT_PREDICATE: &str = "workspace-claim";

/// Maximum accepted byte length for one provisional claim text.
pub const MAX_CLAIM_TEXT_BYTES: u64 = 65_536;

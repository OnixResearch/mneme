//! Inspection and explicit edge-decision data for the cluster explorer.

/// A document reference navigable via `mneme-desktop` document open/preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentLink {
    pub record_id: mneme_core::RecordId,
    pub title: String,
    pub path: Option<String>,
    pub source_revision_id: Option<mneme_core::RecordId>,
}

/// Detailed read-only provenance inspector for one selected node.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeInspector {
    pub metadata: super::super::views::ViewMetadata,
    pub node: super::surface::ExplorerNode,
    pub properties: Vec<super::super::views::entities::PropertyControl>,
    pub documents: Vec<DocumentLink>,
    pub incident_edges: Vec<super::surface::ExplorerEdge>,
}

/// Detailed read-only provenance inspector for one selected edge.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeInspector {
    pub metadata: super::super::views::ViewMetadata,
    pub edge: super::surface::ExplorerEdge,
    pub from_label: String,
    pub to_label: String,
    pub recorded: mneme_core::RecordedTime,
    pub scope: mneme_core::ScopeId,
    pub source_revision: Option<mneme_core::RecordId>,
    pub source_document: Option<DocumentLink>,
    pub span: Option<(u64, u64)>,
    pub quote: Option<String>,
    pub cosine: Option<String>,
    pub shared_terms: Vec<String>,
    pub datalog_supports: Vec<String>,
    pub blocker_id: Option<String>,
    pub decision_rationale: Option<String>,
    pub decided_by: Option<String>,
    pub properties: Vec<super::super::views::entities::PropertyControl>,
    pub availability_note: String,
}

/// Declares the decision kinds together with the revision stamp each records,
/// so a new decision cannot be added without its committed action and status.
macro_rules! define_edge_decision_kind {
    (
        $(
            $variant:ident => ($action_name:literal, $status_symbol:literal)
        ),+ $(,)?
    ) => {
        /// User decision committed on a `proposed` relation edge.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        // Each edge decision requires a committed action and status.
        #[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
        pub enum EdgeDecisionKind {
            $($variant,)+
        }

        #[derive(Clone, Copy)]
        struct DecisionStamp {
            action_name: &'static str,
            status_symbol: &'static str,
        }

        const DECISION_KIND_COUNT: usize = [$(stringify!($variant)),+].len();
        const DECISION_STAMPS: [DecisionStamp; DECISION_KIND_COUNT] = [
            $(
                DecisionStamp {
                    action_name: $action_name,
                    status_symbol: $status_symbol,
                },
            )+
        ];

        impl EdgeDecisionKind {
            /// `(action_name, status_symbol)` recorded on the committed revision.
            pub const fn stamp(self) -> (&'static str, &'static str) {
                let stamp = DECISION_STAMPS[self as usize];
                (stamp.action_name, stamp.status_symbol)
            }
        }
    };
}

define_edge_decision_kind! {
    Accept => ("accept", "accepted"),
    Reject => ("reject", "rejected"),
}

/// Request to commit an explicit Accept or Reject decision on a `proposed` edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdgeDecisionRequest {
    pub edge: mneme_core::RecordId,
    pub expected_revision: mneme_core::RevisionId,
    pub base: super::super::views::ViewMetadata,
    pub decision: EdgeDecisionKind,
    pub rationale: String,
    pub blocker_id: Option<String>,
}

/// Outcome of committing an edge review decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdgeDecisionOutcome {
    pub revision: mneme_core::WorkspaceRevisionId,
    pub generation: u64,
    pub status_message: String,
}

//! Deterministic selection over engine-admitted items. Exposure affects ordering
//! only. Canonical support counts, ancestry, acceptance and authority pass through.

use serde::{Deserialize, Serialize};
use super::{Pin, Role};

pub const POLICY: &str = "mneme.direction-context/1";
pub const MAX_ITEMS: usize = 128;
pub const MAX_BYTES: usize = 262_144;
pub const MAX_VISITS: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub items: usize,
    pub bytes: usize,
    pub visits: usize,
}

impl Default for Limits {
    fn default() -> Self { Self { items: 32, bytes: 32_768, visits: 512 } }
}

impl Limits {
    pub fn validate(&self) -> Result<(), String> {
        if self.items == 0 || self.items > MAX_ITEMS || self.bytes == 0
            || self.bytes > MAX_BYTES || self.visits == 0 || self.visits > MAX_VISITS {
            Err("unsupported context limits".to_owned())
        } else { Ok(()) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exposure {
    pub pin: Pin,
    pub selections: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Authority {
    ProjectFact,
    AdvisoryGuidance,
    /// Only an explicitly imported native-owner result may carry this class.
    /// The class is not a Mneme permission, acceptance or gate receipt.
    PolicyConstraint,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Support {
    pub status: String,
    pub applicable: Option<bool>,
    pub independent: Option<usize>,
    pub shared_ancestry: Option<bool>,
    pub roots: Vec<Pin>,
    pub citations: Vec<Citation>,
    pub derivations: Vec<Derivation>,
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Derivation {
    pub pin: Pin,
    pub rule: String,
    pub rule_version: i64,
    pub eligible: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Citation {
    pub evidence: Pin,
    pub source: Pin,
    pub source_digest: Option<String>,
    /// Engine-native inclusive UTF-8 offsets; not rendered-view offsets.
    pub byte_start: Option<u64>,
    pub byte_end: Option<u64>,
    pub relation: String,
    pub eligible: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub role: Role,
    pub pin: Pin,
    pub text: String,
    pub quote: bool,
    pub quote_span: Option<(u64, u64)>,
    pub authority: Authority,
    pub owner: Option<super::NativeRef>,
    pub support: Support,
    /// Why this was selected; not evidence or a claim of completeness.
    pub selection_reason: String,
    pub exposure: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Omission {
    /// `None` deliberately withholds inaccessible identities.
    pub pin: Option<Pin>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    /// UTF-8 bytes of selected item text, not tokens and not total JSON size.
    pub final_text_bytes: usize,
    pub final_items: usize,
    pub retrieval_visits: usize,
    pub preparation_bytes: usize,
    pub reranked_items: usize,
    /// Unknown is not zero cost. Backend internal preparation is not measured.
    pub backend_preparation_work: Option<u64>,
    pub backend_preparation_unit: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selected {
    pub items: Vec<Item>,
    pub omissions: Vec<Omission>,
    pub budget: Budget,
    pub execution: String,
    pub coverage: String,
    pub absence_established: bool,
}

/// Items must already be scope/retention/correction filtered by the engine.
/// Whole-item omission keeps exact quotes exact; no excerpt is rewritten.
pub fn select(mut items: Vec<Item>, limits: &Limits, mut omissions: Vec<Omission>,
    visits: usize, preparation_bytes: usize, retrieval_complete: bool) -> Result<Selected, String> {
    limits.validate()?;
    if items.len() > MAX_VISITS || visits > limits.visits {
        return Err("context preparation exceeded its admitted bound".to_owned());
    }
    items.sort_by(|left, right| priority(left.role).cmp(&priority(right.role))
        .then_with(|| right.exposure.cmp(&left.exposure))
        .then_with(|| left.pin.cmp(&right.pin))
        .then_with(|| left.role.cmp(&right.role)));
    let reranked_items = items.len();
    let mut selected = Vec::with_capacity(limits.items.min(items.len()));
    let mut used = 0;
    for item in items {
        let reason = if selected.len() >= limits.items { Some("item-limit") }
            else if item.text.len() > limits.bytes.saturating_sub(used) { Some("text-byte-limit") }
            else { None };
        if let Some(reason) = reason {
            omissions.push(Omission { pin: Some(item.pin), reason: reason.to_owned() });
        } else {
            used += item.text.len();
            selected.push(item);
        }
    }
    let partial = !retrieval_complete || !omissions.is_empty();
    Ok(Selected {
        budget: Budget { final_items: selected.len(), final_text_bytes: used,
            retrieval_visits: visits, preparation_bytes, reranked_items,
            backend_preparation_work: None, backend_preparation_unit: None },
        items: selected, omissions,
        execution: if partial { "partial" } else { "complete" }.to_owned(),
        coverage: "selected-context-only; unselected blockers and counterevidence remain unknown".to_owned(),
        absence_established: false,
    })
}

fn priority(role: Role) -> u8 {
    match role {
        Role::Obligation | Role::UnknownOutcome => 0,
        Role::Decision | Role::Assumption | Role::Alternative | Role::Evidence | Role::ObservedOutcome => 1,
        Role::FailedAttempt | Role::Attempt | Role::Checkpoint | Role::Investigation => 2,
        _ => 3,
    }
}

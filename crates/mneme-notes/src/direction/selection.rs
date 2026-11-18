//! Deterministic selection over engine-admitted items. Exposure affects ordering
//! only. Canonical support counts, ancestry, acceptance and authority pass through.

use serde::{Deserialize, Serialize};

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
    fn default() -> Self {
        Self::STANDARD
    }
}

impl Limits {
    /// The bounds a context query uses unless it asks for others.
    pub const STANDARD: Self = Self {
        items: 32,
        bytes: 32_768,
        visits: 512,
    };

    pub fn validate(&self) -> Result<(), String> {
        if self.items == 0
            || self.items > MAX_ITEMS
            || self.bytes == 0
            || self.bytes > MAX_BYTES
            || self.visits == 0
            || self.visits > MAX_VISITS
        {
            Err("unsupported context limits".to_owned())
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exposure {
    pub pin: crate::direction::Pin,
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
    pub roots: Vec<crate::direction::Pin>,
    pub citations: Vec<Citation>,
    pub derivations: Vec<Derivation>,
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Derivation {
    pub pin: crate::direction::Pin,
    pub rule: String,
    pub rule_version: i64,
    pub eligible: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Citation {
    pub evidence: crate::direction::Pin,
    pub source: crate::direction::Pin,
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
    pub role: crate::direction::Role,
    pub pin: crate::direction::Pin,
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
    pub pin: Option<crate::direction::Pin>,
    pub reason: String,
}

/// What preparing the candidate items cost, and whether retrieval read every
/// candidate its bound admitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preparation {
    pub visits: u64,
    pub bytes: u64,
    pub retrieval: Retrieval,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retrieval {
    Complete,
    /// Stopped at a bound, or a candidate or its owner could not be read.
    Partial,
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
pub fn select(
    mut items: Vec<Item>,
    limits: &Limits,
    mut omissions: Vec<Omission>,
    preparation: Preparation,
) -> Result<Selected, String> {
    limits.validate()?;
    let over_bound = || "context preparation exceeded its admitted bound".to_owned();
    let visits = usize::try_from(preparation.visits).map_err(|_| over_bound())?;
    let preparation_bytes = usize::try_from(preparation.bytes).map_err(|_| over_bound())?;
    if items.len() > MAX_VISITS || visits > limits.visits {
        return Err(over_bound());
    }
    items.sort_by(|left, right| {
        priority(left.role)
            .cmp(&priority(right.role))
            .then_with(|| right.exposure.cmp(&left.exposure))
            .then_with(|| left.pin.cmp(&right.pin))
            .then_with(|| left.role.cmp(&right.role))
    });
    let reranked_items = items.len();
    let mut selected = Vec::with_capacity(limits.items.min(items.len()));
    let mut used = 0;
    for item in items {
        let reason = if selected.len() >= limits.items {
            Some("item-limit")
        } else if item.text.len() > limits.bytes.saturating_sub(used) {
            Some("text-byte-limit")
        } else {
            None
        };
        if let Some(reason) = reason {
            omissions.push(Omission {
                pin: Some(item.pin),
                reason: reason.to_owned(),
            });
        } else {
            used += item.text.len();
            selected.push(item);
        }
    }
    let is_partial = preparation.retrieval == Retrieval::Partial || !omissions.is_empty();
    Ok(Selected {
        budget: Budget {
            final_items: selected.len(),
            final_text_bytes: used,
            retrieval_visits: visits,
            preparation_bytes,
            reranked_items,
            backend_preparation_work: None,
            backend_preparation_unit: None,
        },
        items: selected,
        omissions,
        execution: if is_partial { "partial" } else { "complete" }.to_owned(),
        coverage: "selected-context-only; unselected blockers and counterevidence remain unknown"
            .to_owned(),
        absence_established: false,
    })
}

fn priority(role: crate::direction::Role) -> u8 {
    match role {
        crate::direction::Role::Obligation | crate::direction::Role::UnknownOutcome => 0,
        crate::direction::Role::Decision
        | crate::direction::Role::Assumption
        | crate::direction::Role::Alternative
        | crate::direction::Role::Evidence
        | crate::direction::Role::ObservedOutcome => 1,
        crate::direction::Role::FailedAttempt
        | crate::direction::Role::Attempt
        | crate::direction::Role::Checkpoint
        | crate::direction::Role::Investigation => 2,
        _ => 3,
    }
}

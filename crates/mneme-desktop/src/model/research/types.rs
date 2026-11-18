//! Application workflow records, not a second evidence or ADR authority.

use serde::{Deserialize, Serialize};

pub const VERSION: u32 = 1;
pub const MAX_BYTES: usize = 256 * 1024;
pub const MAX_ITEMS: usize = 128;
pub const MAX_LINKS: usize = 256;
pub const MAX_TEXT: usize = 8192;
pub const MAX_PAGE: u32 = 32;

/// A canonical record revision, never an unversioned path or display label.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordPin {
    pub record: String,
    pub revision: String,
}

impl RecordPin {
    pub fn new(record: mneme_core::RecordId, revision: mneme_core::RevisionId) -> Self {
        Self {
            record: record.to_hex(),
            revision: revision.to_hex(),
        }
    }

    pub fn ids(&self) -> Result<(mneme_core::RecordId, mneme_core::RevisionId), String> {
        Ok((
            mneme_core::RecordId::from_hex(&self.record).map_err(str::to_owned)?,
            mneme_core::RevisionId::from_hex(&self.revision).map_err(str::to_owned)?,
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AlternativeStatus {
    Considered,
    Recommended,
    Rejected,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alternative {
    pub id: String,
    pub title: String,
    pub approach: String,
    pub status: AlternativeStatus,
    pub reason: String,
}

/// An invocation and its observation are separate from the idea it exercises.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Pending,
    FailedImplementation,
    EvidenceAgainstIdea,
    UnsupportedEnvironment,
    InconclusiveMeasurement,
    ObservedSuccess,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attempt {
    pub id: String,
    pub alternative: String,
    pub setup: String,
    pub sources: Vec<RecordPin>,
    pub artifacts: Vec<RecordPin>,
    pub outcome: Outcome,
    pub observation: String,
    /// Missing artifacts are stated, never filled with a historical run.
    pub unavailable: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assumption {
    pub id: String,
    pub statement: String,
    pub claim: RecordPin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChoiceKind {
    Proposed,
    LocalResearch,
}

/// Native acceptance deliberately is NOT a variant of a locally writable choice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub id: String,
    pub option: String,
    pub kind: ChoiceKind,
    pub maker: String,
    pub rationale: String,
    pub effective_scope: String,
    pub authority_policy: String,
    pub assumptions: Vec<String>,
    /// Existing engine claims; their support/lifecycle is computed by the engine.
    pub claims: Vec<RecordPin>,
    pub subsequent_work: Vec<String>,
    pub supersedes: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Owner {
    OpenSpec,
    Cairn,
    Kiln,
    CandidateVerifier,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeWork {
    pub id: String,
    pub owner: Owner,
    pub identity: String,
    pub version: String,
    pub source: RecordPin,
    /// A planning cue, explicitly NOT trusted acceptance or verification.
    pub cue: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Relation {
    #[default]
    Organization,
    Prerequisite,
    Support,
    Challenge,
    Provenance,
    Supersession,
    ProducedByAttempt,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub from: String,
    pub to: String,
    pub relation: Relation,
    /// Support/challenge edges must name the engine evidence that owns the meaning.
    pub evidence: Option<RecordPin>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attachment {
    pub id: String,
    /// An investigation item, or an exact native work identity listed in work.
    pub target: String,
    pub citation: super::passage::Citation,
    pub interpretation: String,
    pub relation: Relation,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Investigation {
    pub version: u32,
    pub question: String,
    pub interpretation: String,
    pub unresolved: Vec<String>,
    pub alternatives: Vec<Alternative>,
    pub assumptions: Vec<Assumption>,
    pub attempts: Vec<Attempt>,
    pub decisions: Vec<Decision>,
    pub work: Vec<NativeWork>,
    pub links: Vec<Link>,
    pub passages: Vec<Attachment>,
    /// Captured owner receipts, not locally editable native decisions.
    pub adrs: Vec<super::native::Adr>,
}

impl Investigation {
    pub fn new(question: String) -> Self {
        Self {
            version: VERSION,
            question,
            interpretation: String::new(),
            unresolved: Vec::new(),
            alternatives: Vec::new(),
            assumptions: Vec::new(),
            attempts: Vec::new(),
            decisions: Vec::new(),
            work: Vec::new(),
            links: Vec::new(),
            passages: Vec::new(),
            adrs: Vec::new(),
        }
    }

    pub fn pins(&self) -> Vec<&RecordPin> {
        self.assumptions
            .iter()
            .map(|a| &a.claim)
            .chain(self.decisions.iter().flat_map(|d| d.claims.iter()))
            .chain(
                self.attempts
                    .iter()
                    .flat_map(|a| a.sources.iter().chain(a.artifacts.iter())),
            )
            .chain(self.work.iter().map(|w| &w.source))
            .chain(self.links.iter().filter_map(|l| l.evidence.as_ref()))
            .collect()
    }

    pub fn validate(&self) -> Result<(), String> {
        self.check_bounds()?;
        let ids = self.identities()?;
        self.check_entries()?;
        self.check_decisions()?;
        self.check_links(&ids)?;
        self.check_attachments(&ids)
    }

    /// Version, encoded size and item/link counts.
    fn check_bounds(&self) -> Result<(), String> {
        if self.version != VERSION
            || serde_json::to_vec(self).map_err(|e| e.to_string())?.len() > MAX_BYTES
        {
            return Err("unsupported or oversized investigation".to_owned());
        }
        check_required_text(&self.question)?;
        check_text(&self.interpretation)?;
        let count = self.alternatives.len()
            + self.assumptions.len()
            + self.attempts.len()
            + self.decisions.len()
            + self.work.len()
            + self.passages.len()
            + self.adrs.len();
        if count > MAX_ITEMS || self.links.len() > MAX_LINKS || self.unresolved.len() > MAX_ITEMS {
            return Err("investigation item/link bound exceeded".to_owned());
        }
        Ok(())
    }

    /// Every item identity, with the investigation itself: none empty,
    /// duplicated or overlong.
    fn identities(&self) -> Result<std::collections::BTreeSet<String>, String> {
        let mut ids = std::collections::BTreeSet::from(["investigation".to_owned()]);
        for id in self
            .alternatives
            .iter()
            .map(|x| &x.id)
            .chain(self.assumptions.iter().map(|x| &x.id))
            .chain(self.attempts.iter().map(|x| &x.id))
            .chain(self.decisions.iter().map(|x| &x.id))
            .chain(self.work.iter().map(|x| &x.id))
            .chain(self.passages.iter().map(|x| &x.id))
        {
            if id.is_empty() || id.len() > 128 || !ids.insert(id.clone()) {
                return Err("empty, duplicate or overlong item identity".to_owned());
            }
        }
        Ok(ids)
    }

    /// Open questions, alternatives, assumptions and attempts.
    fn check_entries(&self) -> Result<(), String> {
        for text in &self.unresolved {
            check_required_text(text)?;
        }
        for a in &self.alternatives {
            check_required_text(&a.title)?;
            check_required_text(&a.approach)?;
            // A rejected alternative must say why.
            if a.status == AlternativeStatus::Rejected {
                check_required_text(&a.reason)?;
            } else {
                check_text(&a.reason)?;
            }
        }
        for a in &self.assumptions {
            check_required_text(&a.statement)?;
        }
        for a in &self.attempts {
            if !self.alternatives.iter().any(|o| o.id == a.alternative) {
                return Err("attempt names no alternative".to_owned());
            }
            check_required_text(&a.setup)?;
            // A finished attempt must record what was observed.
            if a.outcome == Outcome::Pending {
                check_text(&a.observation)?;
            } else {
                check_required_text(&a.observation)?;
            }
            for reason in &a.unavailable {
                check_required_text(reason)?;
            }
            if a.outcome != Outcome::Pending && a.artifacts.is_empty() && a.unavailable.is_empty() {
                return Err(
                    "an observed outcome needs an artifact or explicit missing-artifact disclosure"
                        .to_owned(),
                );
            }
        }
        Ok(())
    }

    /// Decisions name real options, assumptions, work and predecessors;
    /// native work and every pin are well formed.
    fn check_decisions(&self) -> Result<(), String> {
        for d in &self.decisions {
            if !self.alternatives.iter().any(|a| a.id == d.option) {
                return Err("decision names no option".to_owned());
            }
            for text in [
                &d.maker,
                &d.rationale,
                &d.effective_scope,
                &d.authority_policy,
            ] {
                check_required_text(text)?;
            }
            for assumption in &d.assumptions {
                if !self.assumptions.iter().any(|a| a.id == *assumption) {
                    return Err("decision names no assumption".to_owned());
                }
            }
            for work in &d.subsequent_work {
                if !self.work.iter().any(|w| w.id == *work) {
                    return Err("decision names no native work".to_owned());
                }
            }
            if let Some(previous) = &d.supersedes
                && !self
                    .decisions
                    .iter()
                    .any(|p| p.id == *previous && p.id != d.id)
            {
                return Err("decision supersedes no prior decision".to_owned());
            }
        }
        for w in &self.work {
            for t in [&w.identity, &w.version, &w.cue] {
                check_required_text(t)?;
            }
        }
        for pin in self.pins() {
            pin.ids()?;
        }
        Ok(())
    }

    /// Relationship endpoints, evidence authority and acyclic orderings.
    fn check_links(&self, ids: &std::collections::BTreeSet<String>) -> Result<(), String> {
        for link in &self.links {
            if !ids.contains(&link.from) || !ids.contains(&link.to) {
                return Err("relationship endpoint missing".to_owned());
            }
            if matches!(link.relation, Relation::Support | Relation::Challenge)
                && link.evidence.is_none()
            {
                return Err("support/challenge requires an exact engine evidence record".to_owned());
            }
            if !matches!(link.relation, Relation::Support | Relation::Challenge)
                && link.evidence.is_some()
            {
                return Err(
                    "organizational and work edges cannot borrow evidence authority".to_owned(),
                );
            }
            if link.relation == Relation::ProducedByAttempt
                && !self.attempts.iter().any(|a| a.id == link.to)
            {
                return Err("production edge must point to an attempt".to_owned());
            }
        }
        for relation in [
            Relation::Prerequisite,
            Relation::Provenance,
            Relation::Supersession,
        ] {
            let edges = self
                .links
                .iter()
                .filter(|l| l.relation == relation)
                .map(|l| (l.from.as_str(), l.to.as_str()));
            acyclic(edges)?;
        }
        acyclic(
            self.decisions
                .iter()
                .filter_map(|d| d.supersedes.as_deref().map(|p| (d.id.as_str(), p))),
        )?;
        Ok(())
    }

    /// Passage attachments and native ADR receipts.
    fn check_attachments(&self, ids: &std::collections::BTreeSet<String>) -> Result<(), String> {
        for attachment in &self.passages {
            if !ids.contains(&attachment.target) {
                return Err("passage target missing".to_owned());
            }
            attachment.citation.validate()?;
            check_text(&attachment.interpretation)?;
            if !matches!(
                attachment.relation,
                Relation::Support | Relation::Challenge | Relation::Organization
            ) {
                return Err(
                    "passage attachment relation must be support, challenge or organization"
                        .to_owned(),
                );
            }
        }
        for adr in &self.adrs {
            adr.validate()?;
        }
        Ok(())
    }

    /// An existing choice, attempt or receipt is immutable. Changes of mind append.
    pub fn preserves(&self, previous: &Self) -> Result<(), String> {
        if !previous.alternatives.iter().all(|old| {
            self.alternatives.iter().any(|new| {
                old.id == new.id
                    && old.title == new.title
                    && old.approach == new.approach
                    && (old.status != AlternativeStatus::Rejected || old == new)
            })
        }) {
            return Err("retain considered/rejected alternatives; add a new alternative rather than erase an idea".to_owned());
        }
        if !previous
            .decisions
            .iter()
            .all(|old| self.decisions.contains(old))
            || !previous.attempts.iter().all(|old| {
                self.attempts.contains(old)
                    || (old.outcome == Outcome::Pending
                        && self.attempts.iter().any(|new| {
                            new.id == old.id
                                && new.alternative == old.alternative
                                && new.setup == old.setup
                                && new.sources == old.sources
                                && old.artifacts.iter().all(|a| new.artifacts.contains(a))
                        }))
            })
            || !previous.adrs.iter().all(|old| self.adrs.contains(old))
        {
            return Err(
                "retain prior decisions, attempts and native receipts; append a successor instead"
                    .to_owned(),
            );
        }
        Ok(())
    }
}

/// Optional text: bounded and free of NUL.
pub fn check_text(text: &str) -> Result<(), String> {
    if text.len() > MAX_TEXT || text.contains('\0') {
        Err("required text is empty, contains NUL or exceeds 8192 UTF-8 bytes".to_owned())
    } else {
        Ok(())
    }
}

/// Required text: optional text's bounds, and not blank.
pub fn check_required_text(text: &str) -> Result<(), String> {
    check_text(text)?;
    if text.trim().is_empty() {
        return Err("required text is empty, contains NUL or exceeds 8192 UTF-8 bytes".to_owned());
    }
    Ok(())
}

fn acyclic<'a>(edges: impl Iterator<Item = (&'a str, &'a str)>) -> Result<(), String> {
    let edges: Vec<_> = edges.collect();
    for (start, _) in &edges {
        let mut pending = vec![*start];
        let mut seen = std::collections::BTreeSet::new();
        while let Some(node) = pending.pop() {
            if !seen.insert(node) {
                continue;
            }
            for (_, next) in edges.iter().filter(|(from, _)| *from == node) {
                if next == start {
                    return Err(
                        "cycle in prerequisite, provenance or supersession relation".to_owned()
                    );
                }
                pending.push(next);
            }
        }
    }
    Ok(())
}

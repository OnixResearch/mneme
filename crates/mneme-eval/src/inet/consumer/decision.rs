//! The pure admission decision.
//!
//! Refusals serialize as their stable typed reason: a unit reason as its
//! kebab-case name (`"corrupt-record"`), a crossed computation as
//! `{"crossed-computation": "<lattice binding field>"}` and a supersession as
//! `{"superseded": ["snapshot", "schema", "authorization", "erasure"]}`
//! restricted to the bindings that are stale.

/// One Mneme-owned binding that can be superseded.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Supersession {
    /// The workspace committed a newer revision.
    Snapshot,
    /// The feature or result schema changed.
    Schema,
    /// The principal or its authorized scope set changed.
    Authorization,
    /// An erasure barrier advanced the eligibility generation.
    Erasure,
}

/// A computation binding that a returned document contradicts, named by its
/// Lattice binding field.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ComputationField {
    /// `program_identity`.
    ProgramIdentity,
    /// `inputs_identity`.
    InputsIdentity,
    /// `producer_revision`.
    ProducerRevision,
    /// `net_contract`.
    NetContract,
    /// `rule_table`.
    RuleTable,
}

/// Why a result is not usable.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Refusal {
    /// The record's format, version or identity does not verify.
    CorruptRecord,
    /// The document is not a `lattice.pure-inet-result.v1` document.
    UnsupportedResultSchema,
    /// A required document field is missing or has the wrong type.
    MalformedDocument,
    /// The document is a diagnostic or otherwise not an authoritative
    /// complete evaluation.
    NotAuthoritative,
    /// The document was produced for a different consumer binding.
    ForeignBinding,
    /// The document names a different computation than the one requested.
    CrossedComputation(ComputationField),
    /// The result is a JSON number or not a canonical decimal I64.
    NonCanonicalResult,
    /// The result differs from the independent `i128` score oracle.
    IncorrectResult,
    /// The record belongs to another workspace.
    ForeignWorkspace,
    /// The current state could not be read; nothing is admitted.
    StateUnavailable,
    /// Otherwise valid, but these bindings are no longer current, in
    /// snapshot, schema, authorization, erasure order. Never empty.
    Superseded(Vec<Supersession>),
}

/// An admitted result: usable under the bindings it was checked against.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Admitted {
    /// The exact score.
    pub score: i64,
    /// The consumer binding it was admitted under.
    pub consumer_binding: String,
}

/// The bindings in `bound` that `current` supersedes, in declared order.
pub fn superseded(
    bound: &super::request::Bindings,
    current: &super::request::Bindings,
) -> Vec<Supersession> {
    [
        (
            Supersession::Snapshot,
            bound.snapshot.revision == current.snapshot.revision,
        ),
        (Supersession::Schema, bound.schema == current.schema),
        (
            Supersession::Authorization,
            bound.authorization == current.authorization,
        ),
        (Supersession::Erasure, bound.erasure == current.erasure),
    ]
    .into_iter()
    .filter(|(_, is_current)| !is_current)
    .map(|(binding, _)| binding)
    .collect()
}

/// Decide whether `document` is a usable result for `record` under the
/// `current` bindings.
///
/// The record is verified first, then the document is checked as a complete,
/// authoritative, correctly bound and exact result, and only then are the
/// bindings compared, so [`Refusal::Superseded`] always means an otherwise
/// valid result.
pub fn admit(
    record: &super::request::BindingRecord,
    document: &serde_json::Value,
    current: &super::request::Bindings,
) -> Result<Admitted, Refusal> {
    let is_record_valid = record.format == super::contract::BINDING_FORMAT
        && record.version == super::contract::BINDING_VERSION
        && super::request::binding_identity(&record.bindings, &record.computation)
            .is_ok_and(|identity| identity == record.consumer_binding);
    if !is_record_valid {
        return Err(Refusal::CorruptRecord);
    }
    let score = super::document::complete_result(record, document)?;
    let expected = crate::inet::score_oracle(
        crate::inet::protocol::ScoreFeatures {
            x: record.computation.x,
            y: record.computation.y,
        },
        &score_domain(),
    )
    .map_err(|_| Refusal::IncorrectResult)?;
    if score != expected {
        return Err(Refusal::IncorrectResult);
    }
    debug_assert_eq!(
        document["binding"]["consumer_binding"].as_str(),
        Some(record.consumer_binding.as_str())
    );
    if record.bindings.snapshot.workspace != current.snapshot.workspace {
        return Err(Refusal::ForeignWorkspace);
    }
    let stale = superseded(&record.bindings, current);
    if !stale.is_empty() {
        return Err(Refusal::Superseded(stale));
    }
    debug_assert_eq!(&record.bindings, current);
    Ok(Admitted {
        score,
        consumer_binding: record.consumer_binding.clone(),
    })
}

/// The frozen score's feature domain.
fn score_domain() -> crate::inet::protocol::ScoreDomain {
    crate::inet::protocol::ScoreDomain {
        revision: "score-7x-3y-safe-domain/1".to_owned(),
        minimum_feature: 0,
        maximum_feature: super::contract::MAXIMUM_FEATURE,
    }
}

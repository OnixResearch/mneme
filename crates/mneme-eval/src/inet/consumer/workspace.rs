//! Imperative shell: read the workspace and the caller's authorization,
//! author the Lattice artifacts, and gather current bindings for admission.

/// The authenticated principal and the exact scopes it may read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Authorization {
    principal: String,
    scopes: std::collections::BTreeSet<mneme_core::ScopeId>,
}

impl Authorization {
    /// An authorization for `principal` over a nonempty scope set.
    pub fn new(
        principal: impl Into<String>,
        scopes: impl IntoIterator<Item = mneme_core::ScopeId>,
    ) -> Result<Self, String> {
        let principal = principal.into();
        let scopes = scopes
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>();
        if principal.trim().is_empty() || scopes.is_empty() {
            return Err("an authorization needs a principal and at least one scope".to_owned());
        }
        Ok(Authorization { principal, scopes })
    }

    /// The authorization a loaded local API session carries.
    pub fn from_session(session: &mneme_api::LocalSession) -> Result<Self, String> {
        Authorization::new(session.principal.clone(), session.scopes().cloned())
    }

    fn binding(&self) -> super::request::AuthorizationBinding {
        super::request::AuthorizationBinding {
            principal: self.principal.clone(),
            scopes: self.scopes.iter().map(ToString::to_string).collect(),
        }
    }
}

/// A bound request and the exact artifact bytes to hand to Lattice.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Prepared {
    /// The durable binding record; keep it until the result is used.
    pub record: super::request::BindingRecord,
    /// Program artifact bytes ([`super::contract::SCORE_PROGRAM`]).
    pub program: Vec<u8>,
    /// Input artifact bytes for the extracted features.
    pub inputs: Vec<u8>,
}

/// Extract the score features from the current authorized snapshot and bind
/// a request to it.
///
/// Scope filtering precedes extraction: `x` counts the snapshot's records in
/// authorized scopes and `y` the source revisions among them. Revision,
/// eligibility generation and records are read as one pinned snapshot; a
/// barrier that advances in between fails the read instead of mixing states.
/// A feature outside `0..=1_000_000` is refused, never clamped.
pub fn prepare(
    workspace: &mneme_store::Workspace,
    authorization: &Authorization,
) -> Result<Prepared, String> {
    let status = workspace.status().map_err(|error| error.to_string())?;
    let snapshot = workspace
        .snapshot_at(status.revision, Some(status.eligibility_generation))
        .map_err(|error| error.to_string())?;
    debug_assert_eq!(snapshot.revision, status.revision);
    let bindings = super::request::Bindings {
        snapshot: super::request::SnapshotBinding {
            workspace: genesis(workspace)?,
            revision: snapshot.revision.to_hex(),
        },
        schema: super::request::SchemaBinding::current(),
        authorization: authorization.binding(),
        erasure: super::request::ErasureBinding {
            eligibility_generation: snapshot.eligibility_generation,
        },
    };
    let authorized = snapshot
        .records
        .iter()
        .filter(|record| authorization.scopes.contains(&record.scope))
        .collect::<Vec<_>>();
    let sources = authorized
        .iter()
        .filter(|record| record.kind == mneme_core::RecordKind::SourceRevision)
        .count();
    debug_assert!(sources <= authorized.len());
    let features = super::request::Features {
        x: feature(authorized.len())?,
        y: feature(sources)?,
    };
    let program = super::contract::SCORE_PROGRAM.as_bytes().to_vec();
    let inputs = super::request::render_inputs(features).into_bytes();
    let computation = super::request::Computation {
        program_identity: blake3::hash(&program).to_hex().to_string(),
        program_bytes: length(&program)?,
        inputs_identity: blake3::hash(&inputs).to_hex().to_string(),
        inputs_bytes: length(&inputs)?,
        x: features.x,
        y: features.y,
        producer_revision: super::contract::PRODUCER_REVISION.to_owned(),
        net_contract: super::contract::NET_CONTRACT.to_owned(),
        rule_table: super::contract::RULE_TABLE.to_owned(),
    };
    Ok(Prepared {
        record: super::request::BindingRecord::new(bindings, computation)?,
        program,
        inputs,
    })
}

/// The bindings that are current now under `schema`.
///
/// Revision and eligibility generation come from one read transaction.
pub fn current_bindings(
    workspace: &mneme_store::Workspace,
    authorization: &Authorization,
    schema: &super::request::SchemaBinding,
) -> Result<super::request::Bindings, String> {
    let status = workspace.status().map_err(|error| error.to_string())?;
    Ok(super::request::Bindings {
        snapshot: super::request::SnapshotBinding {
            workspace: genesis(workspace)?,
            revision: status.revision.to_hex(),
        },
        schema: schema.clone(),
        authorization: authorization.binding(),
        erasure: super::request::ErasureBinding {
            eligibility_generation: status.eligibility_generation,
        },
    })
}

/// Admit `document` for `record` against the workspace's current state and
/// this build's schemas, immediately before the result is used.
pub fn admit_current(
    workspace: &mneme_store::Workspace,
    authorization: &Authorization,
    record: &super::request::BindingRecord,
    document: &serde_json::Value,
) -> Result<super::decision::Admitted, super::decision::Refusal> {
    admit_against(
        workspace,
        authorization,
        &super::request::SchemaBinding::current(),
        record,
        document,
    )
}

/// Admit `document` for `record` against the workspace's current state under
/// an explicit current `schema`. A state that cannot be read admits nothing.
pub fn admit_against(
    workspace: &mneme_store::Workspace,
    authorization: &Authorization,
    schema: &super::request::SchemaBinding,
    record: &super::request::BindingRecord,
    document: &serde_json::Value,
) -> Result<super::decision::Admitted, super::decision::Refusal> {
    let current = current_bindings(workspace, authorization, schema)
        .map_err(|_| super::decision::Refusal::StateUnavailable)?;
    super::decision::admit(record, document, &current)
}

fn genesis(workspace: &mneme_store::Workspace) -> Result<String, String> {
    workspace
        .genesis_revision()
        .map(|revision| revision.to_hex())
        .map_err(|error| error.to_string())
}

fn feature(count: usize) -> Result<i64, String> {
    i64::try_from(count)
        .ok()
        .filter(|value| *value <= super::contract::MAXIMUM_FEATURE)
        .ok_or_else(|| {
            "a feature is outside the score's safe domain; values are never clamped".to_owned()
        })
}

fn length(bytes: &[u8]) -> Result<u64, String> {
    u64::try_from(bytes.len()).map_err(|_| "artifact length exceeds u64".to_owned())
}

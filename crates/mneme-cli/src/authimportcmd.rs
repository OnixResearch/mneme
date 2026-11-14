//! Bounded local-file adapter for authenticated assertion imports.
//!
//! The issuer policy is host-owned JSON; the bundle is Mneme's strict tagged
//! Preserves JSON. This adapter never grants trust to an issuer named only by
//! the incoming bundle.

use std::io::Read;

use serde::Deserialize;

const MAX_POLICY_BYTES: u64 = 64 * 1024;

/// Arguments for the opt-in local-file import command.
#[derive(clap::Args)]
pub(crate) struct ImportArgs {
    /// Workspace root.
    pub(crate) root: std::path::PathBuf,
    /// Signed tagged-JSON bundle.
    #[arg(long)]
    pub(crate) bundle: std::path::PathBuf,
    /// Host-owned issuer/key/audience/scope policy JSON.
    #[arg(long)]
    pub(crate) policy: std::path::PathBuf,
    /// Workspace audience selected by the local operator.
    #[arg(long)]
    pub(crate) audience: String,
    /// Target scope selected by the local operator (`class:local`).
    #[arg(long)]
    pub(crate) scope: String,
    /// Local actor attribution for the coordinator command.
    #[arg(long)]
    pub(crate) actor: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PolicyDocument {
    schema: String,
    issuer: String,
    key_epoch: u64,
    public_key: String,
    key_state: String,
    generation: u64,
    allowed_audiences: std::collections::BTreeSet<String>,
    allowed_scopes: std::collections::BTreeSet<String>,
    subject_mappings: std::collections::BTreeMap<String, String>,
}

/// Execute one bounded local authenticated import.
pub(crate) fn run(args: ImportArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let policy = read_import_policy(&args.policy)?;
    let bundle_bytes = read_bounded_file(&args.bundle, mneme_memory::MAX_BUNDLE_BYTES)?;
    let authenticated =
        mneme_memory::authenticate_json(&bundle_bytes, &policy).map_err(|error| {
            crate::CliError::Message(format!("import authentication failed: {error}"))
        })?;
    let scope = crate::parse_scope_id(&args.scope)?;
    let trusted_now = crate::now_timestamp()?.nanos().div_euclid(1_000_000_000);
    let mut workspace = crate::open_workspace(&args.root)?;
    let plan = mneme_memory::plan_import(
        &workspace,
        authenticated,
        &policy,
        mneme_memory::ImportRequest {
            audience: &args.audience,
            scope: &scope,
            actor: &args.actor,
            trusted_now_unix_seconds: trusted_now,
        },
    )
    .map_err(|error| crate::CliError::Message(format!("import admission failed: {error}")))?;
    let mapping = plan.mapping();
    let workspace_base = plan.workspace_base();
    let policy_generation = plan.policy_generation();
    let eligibility_generation = plan.eligibility_generation();
    let current_policy = read_import_policy(&args.policy)?;
    let commit_now = crate::now_timestamp()?.nanos().div_euclid(1_000_000_000);
    let outcome = mneme_memory::commit_import(
        &mut workspace,
        plan,
        &current_policy,
        commit_now,
        mneme_memory::Access::Operator,
    )
    .map_err(|error| crate::CliError::Message(format!("import commit failed: {error}")))?;
    let (commit, revision) = match outcome {
        mneme_memory::ImportCommitOutcome::Committed(outcome) => {
            ("committed", Some(outcome.revision.to_hex()))
        }
        mneme_memory::ImportCommitOutcome::AlreadyImported => ("already-imported", None),
    };
    crate::print_json(&serde_json::json!({
        "authentication": "signature-verified",
        "admission": "eligible",
        "commit": commit,
        "lifecycle": "proposed",
        "workspaceBase": workspace_base.to_hex(),
        "workspaceRevision": revision,
        "policyGeneration": policy_generation,
        "eligibilityGeneration": eligibility_generation,
        "mapping": {
            "source": mapping.source.to_hex(),
            "sourceRevision": mapping.source_revision.to_hex(),
            "evidence": mapping.evidence.to_hex(),
            "evidenceRevision": mapping.evidence_revision.to_hex(),
            "assertion": mapping.assertion.to_hex(),
            "assertionRevision": mapping.assertion_revision.to_hex(),
        },
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn read_import_policy(
    path: &std::path::Path,
) -> Result<mneme_memory::ImportPolicy, crate::CliError> {
    let policy_bytes = read_bounded_file(path, MAX_POLICY_BYTES)?;
    let policy_document: PolicyDocument =
        serde_json::from_slice(&policy_bytes).map_err(|error| {
            crate::CliError::Message(format!("invalid issuer policy JSON: {error}"))
        })?;
    if policy_document.schema != "mneme-import-policy-v1" {
        return Err(crate::CliError::Message(
            "unsupported issuer policy schema".to_owned(),
        ));
    }
    let key_state = match policy_document.key_state.as_str() {
        "active" => mneme_memory::KeyState::Active,
        "revoked" => mneme_memory::KeyState::Revoked,
        _ => {
            return Err(crate::CliError::Message(
                "issuer policy keyState must be active or revoked".to_owned(),
            ));
        }
    };
    let public_key = decode_hex::<32>(&policy_document.public_key).ok_or_else(|| {
        crate::CliError::Message("issuer policy publicKey must be 32-byte hex".to_owned())
    })?;
    let allowed_scopes = policy_document
        .allowed_scopes
        .iter()
        .map(|scope| crate::parse_scope_id(scope))
        .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
    let subject_mappings = policy_document
        .subject_mappings
        .iter()
        .map(|(foreign, local)| {
            mneme_core::RecordId::from_hex(local)
                .map(|record| (foreign.clone(), record))
                .map_err(|message| crate::CliError::Message(message.to_owned()))
        })
        .collect::<Result<std::collections::BTreeMap<_, _>, _>>()?;
    mneme_memory::ImportPolicy::new(mneme_memory::ImportPolicyConfig {
        issuer: policy_document.issuer,
        key_epoch: policy_document.key_epoch,
        public_key,
        key_state,
        generation: policy_document.generation,
        allowed_audiences: policy_document.allowed_audiences,
        allowed_scopes,
        subject_mappings,
    })
    .map_err(|error| crate::CliError::Message(format!("invalid issuer policy: {error}")))
}

fn read_bounded_file(path: &std::path::Path, limit: u64) -> Result<Vec<u8>, crate::CliError> {
    let file = std::fs::File::open(path).map_err(|error| {
        crate::CliError::Message(format!("cannot open {}: {error}", path.display()))
    })?;
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| {
            crate::CliError::Message(format!("cannot read {}: {error}", path.display()))
        })?;
    if u64::try_from(bytes.len()).map_or(true, |length| length > limit) {
        return Err(crate::CliError::Message(format!(
            "{} exceeds the {}-byte import limit",
            path.display(),
            limit
        )));
    }
    Ok(bytes)
}

fn decode_hex<const LENGTH: usize>(text: &str) -> Option<[u8; LENGTH]> {
    if text.len() != LENGTH.saturating_mul(2) {
        return None;
    }
    let mut bytes = Vec::with_capacity(LENGTH);
    let (pairs, remainder) = text.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    for [high, low] in pairs {
        let high = hex_nibble(*high)?;
        let low = hex_nibble(*low)?;
        bytes.push((high << 4) | low);
    }
    bytes.try_into().ok()
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        unknown_lints,
        no_unwrap,
        no_expect,
        clippy::unwrap_used,
        clippy::expect_used
    )]

    use super::*;
    use ed25519_dalek::Signer as _;

    #[test]
    fn synthetic_signed_bundle_import_is_local_bounded_and_remains_proposed() {
        let temporary = tempfile::tempdir().expect("temporary directory");
        let root = temporary.path().join("workspace");
        let scope =
            mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");
        let config = mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_000),
            )),
            Box::new(mneme_store::NoFaults),
        );
        let mut workspace = mneme_store::Workspace::create(&root, config).expect("workspace");
        let entity = mneme_core::fixtures::entity();
        let mut memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
        memory
            .commit(mneme_memory::Batch {
                actor: "synthetic-seed".to_owned(),
                scope: scope.clone(),
                idempotency_key: "seed-entity".to_owned(),
                records: vec![mneme_store::RecordDraft {
                    schema_version: entity.schema_version,
                    kind: entity.kind,
                    record_id: entity.record_id,
                    revision_id: entity.revision_id,
                    predecessor: entity.predecessor,
                    scope: entity.scope,
                    payload: entity.payload,
                }],
                source_blobs: Vec::new(),
                publications: Vec::new(),
            })
            .expect("seed entity");
        drop(memory);

        let signing_key = ed25519_dalek::SigningKey::from_bytes(&[0x61; 32]);
        let public_key = signing_key.verifying_key().to_bytes();
        let now = crate::now_timestamp()
            .expect("host time")
            .nanos()
            .div_euclid(1_000_000_000);
        let policy = mneme_memory::ImportPolicy::new(mneme_memory::ImportPolicyConfig {
            issuer: "synthetic-cli-issuer".to_owned(),
            key_epoch: 4,
            public_key,
            key_state: mneme_memory::KeyState::Active,
            generation: 9,
            allowed_audiences: std::collections::BTreeSet::from(["workspace:cedar".to_owned()]),
            allowed_scopes: std::collections::BTreeSet::from([scope.clone()]),
            subject_mappings: std::collections::BTreeMap::from([(
                "foreign-cedar".to_owned(),
                mneme_core::fixtures::entity_id(),
            )]),
        })
        .expect("host policy");
        let source_bytes = b"synthetic signed source for CLI smoke\n".to_vec();
        let source_span =
            mneme_core::SourceSpan::new(0, u64::try_from(source_bytes.len()).expect("length") - 1)
                .expect("source span");
        let mut bundle = mneme_memory::Bundle {
            issuer: policy.issuer().to_owned(),
            key_id: policy.key_id().to_owned(),
            key_epoch: 4,
            external_record: "cli-foreign-record".to_owned(),
            external_revision: "cli-foreign-revision-1".to_owned(),
            audience: "workspace:cedar".to_owned(),
            scope: scope.clone(),
            sequence: 1,
            predecessor: None,
            not_before_unix_seconds: now.saturating_sub(60),
            expires_at_unix_seconds: now.saturating_add(3600),
            source_bytes,
            assertion: mneme_memory::ExternalAssertion {
                subject: "foreign-cedar".to_owned(),
                predicate: "weather-description".to_owned(),
                value: mneme_core::Value::string("false claim: orange sky"),
                stance: mneme_memory::Stance::Affirm,
                valid_time: mneme_core::ValidTime::always(),
                source_span,
                relation: mneme_memory::SupportRelation::Supports,
            },
            signature: [0; 64],
        };
        bundle.signature = signing_key
            .sign(&bundle.canonical_signing_bytes().expect("signed bytes"))
            .to_bytes();
        let policy_path = temporary.path().join("policy.json");
        std::fs::write(
            &policy_path,
            serde_json::to_vec(&serde_json::json!({
                "schema": "mneme-import-policy-v1",
                "issuer": "synthetic-cli-issuer",
                "keyEpoch": 4,
                "publicKey": encode_hex(&public_key),
                "keyState": "active",
                "generation": 9,
                "allowedAudiences": ["workspace:cedar"],
                "allowedScopes": ["project:cedar"],
                "subjectMappings": {
                    "foreign-cedar": mneme_core::fixtures::entity_id().to_hex()
                }
            }))
            .expect("policy JSON"),
        )
        .expect("write synthetic policy");
        let bundle_path = temporary.path().join("bundle.json");
        std::fs::write(
            &bundle_path,
            bundle.to_json_document().expect("bundle document"),
        )
        .expect("write synthetic bundle");

        let args = ImportArgs {
            root: root.clone(),
            bundle: bundle_path.clone(),
            policy: policy_path.clone(),
            audience: "workspace:cedar".to_owned(),
            scope: "project:cedar".to_owned(),
            actor: "synthetic-cli-operator".to_owned(),
        };
        assert_eq!(
            run(args).expect("first CLI import"),
            std::process::ExitCode::SUCCESS
        );
        let reopened = crate::open_workspace(&root).expect("reopen workspace");
        let snapshot = reopened.snapshot().expect("imported snapshot");
        let imported = snapshot
            .records
            .iter()
            .find(|record| record.kind == mneme_core::RecordKind::Assertion)
            .expect("imported proposed assertion");
        assert_eq!(
            imported.assertion_lifecycle(),
            Some(mneme_core::Lifecycle::Proposed)
        );
        let args = ImportArgs {
            root,
            bundle: bundle_path,
            policy: policy_path,
            audience: "workspace:cedar".to_owned(),
            scope: "project:cedar".to_owned(),
            actor: "synthetic-cli-operator".to_owned(),
        };
        assert_eq!(
            run(args).expect("CLI replay"),
            std::process::ExitCode::SUCCESS
        );
        assert_eq!(
            reopened.snapshot().expect("after replay").records.len(),
            snapshot.records.len()
        );
    }

    fn encode_hex(bytes: &[u8]) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut output = String::with_capacity(bytes.len().saturating_mul(2));
        for byte in bytes {
            output.push(HEX[usize::from(byte >> 4)] as char);
            output.push(HEX[usize::from(byte & 0x0f)] as char);
        }
        output
    }
}

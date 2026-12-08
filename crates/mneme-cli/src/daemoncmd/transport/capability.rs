//! Attenuated capability token verification for `mnemed` transports.
//!
//! Reuses `mneme_sync::capability` (`mneme.sync-capability.v1` Ed25519
//! delegation chains + `mneme.sync-revocations.v1` CRDT revocation sets) so
//! HTTP (`X-Mneme-Capability`) and Unix socket (`capability`) requests enforce
//! identical, fail-closed attenuation, expiry, revocation, scope, and
//! authority checks BEFORE any workspace read or write is admitted.

/// Default vault identifier when `--capability-vault` is omitted.
pub(super) const DEFAULT_VAULT_ID: &str = "default";

/// Maximum encoded base64url token string length covering `MAX_CAPABILITY_BYTES`.
const MAX_ENCODED_CAPABILITY_BYTES: usize = 90_000;

/// Base64 chunk width in characters.
const B64_GROUP_CHARS: usize = 4;
/// Base64 sextet shift amounts.
const B64_SHIFT_TOP: u32 = 18;
const B64_SHIFT_MID_HIGH: u32 = 12;
const B64_SHIFT_MID_LOW: u32 = 6;
const BYTE_SHIFT_HIGH: u32 = 16;
const BYTE_SHIFT_MID: u32 = 8;
const BYTE_MASK: u32 = 0xff;
const TWO_PAD_LOW_MASK: u32 = 0x0f;
const ONE_PAD_LOW_MASK: u32 = 0x03;

/// One capability token presented by a client transport.
#[derive(Clone, Debug)]
pub(super) struct Presented {
    /// Raw JSON text or base64url-encoded JSON of `mneme_sync::CapabilityToken`.
    pub(super) raw: String,
    /// Optional explicit presenter `EndpointId` (e.g. `X-Mneme-Presenter`).
    pub(super) presenter: Option<String>,
}

/// Configured capability verification policy for a running daemon.
pub(super) struct Policy {
    trusted_roots: std::collections::BTreeSet<iroh::EndpointId>,
    vault_id: String,
    revocations_path: Option<std::path::PathBuf>,
    requirement: Requirement,
    now: super::Now,
}

/// Whether requests without a capability token are accepted.
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Requirement {
    /// Tokens are optional unless presented; presented tokens are still verified fail-closed.
    Optional,
    /// Every request must present a valid capability token.
    Mandatory,
}

impl Policy {
    /// Build a policy that permits requests without capability tokens, while
    /// still failing closed if a client presents an unconfigured token.
    pub(super) fn permissive(now: super::Now) -> Self {
        Self {
            trusted_roots: std::collections::BTreeSet::new(),
            vault_id: DEFAULT_VAULT_ID.to_owned(),
            revocations_path: None,
            requirement: Requirement::Optional,
            now,
        }
    }

    /// Build a policy from `ServeArgs`.
    pub(super) fn from_args(
        args: &super::ServeArgs,
        now: super::Now,
    ) -> Result<Self, super::DaemonError> {
        let mut trusted_roots = std::collections::BTreeSet::new();
        for text in &args.capability_roots {
            let root = mneme_sync::parse_endpoint_id(text).map_err(|error| {
                super::DaemonError::new(format!("--capability-root {text}: {error}"))
            })?;
            trusted_roots.insert(root);
        }
        let vault_id = args
            .capability_vault
            .as_deref()
            .unwrap_or(DEFAULT_VAULT_ID)
            .trim()
            .to_owned();
        if vault_id.is_empty() {
            return Err(super::DaemonError::new(
                "--capability-vault must not be empty",
            ));
        }
        if args.require_capability && trusted_roots.is_empty() {
            return Err(super::DaemonError::new(
                "--require-capability needs at least one --capability-root",
            ));
        }
        if let Some(path) = args.revocations.as_deref() {
            // Validate revocations file at startup so misconfiguration fails early.
            let _loaded = load_revocations(path).map_err(super::DaemonError::new)?;
        }
        let requirement = if args.require_capability {
            Requirement::Mandatory
        } else {
            Requirement::Optional
        };
        Ok(Self {
            trusted_roots,
            vault_id,
            revocations_path: args.revocations.clone(),
            requirement,
            now,
        })
    }

    /// Whether every request must present a capability token.
    pub(super) fn is_required(&self) -> bool {
        self.requirement == Requirement::Mandatory
    }

    /// Verify `presented` against `(scope, required_authority)` BEFORE any
    /// workspace read or write occurs.
    pub(super) fn authorize(
        &self,
        presented: Option<&Presented>,
        scope: &mneme_core::ScopeId,
        required_authority: mneme_sync::CapabilityAuthority,
    ) -> Result<Option<mneme_sync::VerifiedCapability>, String> {
        let Some(presented) = presented else {
            if self.requirement == Requirement::Mandatory {
                return Err("capability token required".to_owned());
            }
            return Ok(None);
        };
        if self.trusted_roots.is_empty() {
            return Err("capability verification is not configured on this daemon".to_owned());
        }
        let token = decode_token(&presented.raw)?;
        let leaf = token
            .leaf()
            .ok_or_else(|| "capability token has no links".to_owned())?;
        let presenter = match presented.presenter.as_deref() {
            Some(text) => mneme_sync::parse_endpoint_id(text)
                .map_err(|_| "invalid capability presenter identifier".to_owned())?,
            None => leaf.subject,
        };
        let revocations = match self.revocations_path.as_deref() {
            Some(path) => load_revocations(path)?,
            None => mneme_sync::RevocationSet::new(),
        };
        let now_secs = mneme_sync::timestamp_to_epoch_secs((self.now)())
            .map_err(|_| "daemon clock is outside capability epoch range".to_owned())?;
        let request = mneme_sync::VerificationRequest {
            token: &token,
            presenter,
            vault_id: &self.vault_id,
            scope,
            required_authority,
            now_secs,
            trusted_roots: &self.trusted_roots,
            revocations: &revocations,
        };
        let verified = mneme_sync::verify_capability(&request)
            .map_err(|error| format!("capability denied: {error}"))?;
        Ok(Some(verified))
    }
}

/// The minimum capability authority required to execute `command`.
pub(super) fn required_authority(
    command: &mneme_api::ApiCommand,
) -> mneme_sync::CapabilityAuthority {
    match command {
        mneme_api::ApiCommand::Capabilities { .. }
        | mneme_api::ApiCommand::Recall { .. }
        | mneme_api::ApiCommand::Explain { .. }
        | mneme_api::ApiCommand::Resume { .. }
        | mneme_api::ApiCommand::ImageRead { .. }
        | mneme_api::ApiCommand::RecognitionRead { .. }
        | mneme_api::ApiCommand::ProposalInspect { .. }
        | mneme_api::ApiCommand::ReasonQuery { .. } => mneme_sync::CapabilityAuthority::ReadOnly,
        mneme_api::ApiCommand::Record { .. }
        | mneme_api::ApiCommand::Accept { .. }
        | mneme_api::ApiCommand::Revise { .. }
        | mneme_api::ApiCommand::Forget { .. } => mneme_sync::CapabilityAuthority::SyncPush,
    }
}

/// Extract a capability token from a Unix socket request field (`string` or JSON `object`).
pub(super) fn from_unix_request(
    request: &super::protocol::Request,
) -> Result<Option<Presented>, &'static str> {
    let Some(value) = request.capability.as_ref() else {
        if request.presenter.is_some() {
            return Err("presenter requires a capability token");
        }
        return Ok(None);
    };
    let raw = match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Object(_) => value.to_string(),
        serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::Array(_) => {
            return Err("capability must be a token object or base64url string");
        }
    };
    Ok(Some(Presented {
        raw,
        presenter: request.presenter.clone(),
    }))
}

/// Decode a capability token from canonical JSON or base64url (with or without `=` padding).
pub(super) fn decode_token(raw: &str) -> Result<mneme_sync::CapabilityToken, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("capability token must not be empty".to_owned());
    }
    if trimmed.len() > MAX_ENCODED_CAPABILITY_BYTES {
        return Err("capability token exceeds maximum size".to_owned());
    }
    let json_text = if trimmed.starts_with('{') {
        trimmed.to_owned()
    } else {
        let bytes = decode_base64url(trimmed)?;
        String::from_utf8(bytes)
            .map_err(|_| "decoded capability token is not valid UTF-8".to_owned())?
    };
    let max_bytes = usize::try_from(mneme_sync::MAX_CAPABILITY_BYTES)
        .map_err(|_| "capability size limit out of range".to_owned())?;
    if json_text.len() > max_bytes {
        return Err("capability token exceeds MAX_CAPABILITY_BYTES".to_owned());
    }
    let unique = super::protocol::parse_unique(&json_text)
        .map_err(|_| "capability token must be valid JSON without duplicate members".to_owned())?;
    let token: mneme_sync::CapabilityToken = serde_json::from_value(unique)
        .map_err(|_| "capability token does not match mneme.sync-capability.v1".to_owned())?;
    if token.schema != mneme_sync::CAPABILITY_SCHEMA {
        return Err("unsupported capability token schema".to_owned());
    }
    Ok(token)
}

/// Load a revocation set file fail-closed: missing or corrupt files refuse access.
fn load_revocations(path: &std::path::Path) -> Result<mneme_sync::RevocationSet, String> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => {}
        Ok(_) => {
            return Err(format!(
                "revocations file {} must be a regular file",
                path.display()
            ));
        }
        Err(_) => {
            return Err(format!(
                "revocations file {} is unreadable or missing",
                path.display()
            ));
        }
    }
    mneme_sync::RevocationSet::load(path).map_err(|error| format!("revocations policy: {error}"))
}

/// Strict RFC 4648 base64url decoder (with or without `=` padding; rejects
/// non-canonical trailing bits and invalid characters).
fn decode_base64url(input: &str) -> Result<Vec<u8>, String> {
    if !input.is_ascii() {
        return Err("capability token encoding must be ASCII base64url".to_owned());
    }
    let bytes = input.as_bytes();
    let pad_count = bytes.iter().rev().take_while(|byte| **byte == b'=').count();
    if pad_count > 2 {
        return Err("invalid base64url padding".to_owned());
    }
    if pad_count > 0 && !bytes.len().is_multiple_of(B64_GROUP_CHARS) {
        return Err("padded base64url length must be a multiple of 4".to_owned());
    }
    let unpadded_len = bytes.len().saturating_sub(pad_count);
    let data = bytes
        .get(..unpadded_len)
        .ok_or_else(|| "invalid base64url slice".to_owned())?;
    let rem = data.len() % B64_GROUP_CHARS;
    if rem == 1 {
        return Err("invalid base64url length".to_owned());
    }
    let mut out = Vec::with_capacity((data.len() / B64_GROUP_CHARS) * 3 + 2);
    let full_end = data.len().saturating_sub(rem);
    let full = data
        .get(..full_end)
        .ok_or_else(|| "invalid base64url body".to_owned())?;
    for chunk in full.as_chunks::<B64_GROUP_CHARS>().0 {
        let a = decode_sextet(chunk[0])?;
        let b = decode_sextet(chunk[1])?;
        let c = decode_sextet(chunk[2])?;
        let d = decode_sextet(chunk[3])?;
        let triple =
            (a << B64_SHIFT_TOP) | (b << B64_SHIFT_MID_HIGH) | (c << B64_SHIFT_MID_LOW) | d;
        out.push(((triple >> BYTE_SHIFT_HIGH) & BYTE_MASK) as u8);
        out.push(((triple >> BYTE_SHIFT_MID) & BYTE_MASK) as u8);
        out.push((triple & BYTE_MASK) as u8);
    }
    let tail = data
        .get(full_end..)
        .ok_or_else(|| "invalid base64url tail".to_owned())?;
    if tail.len() == 2 {
        let a = decode_sextet(tail[0])?;
        let b = decode_sextet(tail[1])?;
        if (b & TWO_PAD_LOW_MASK) != 0 {
            return Err("non-canonical trailing base64url bits".to_owned());
        }
        let pair = (a << B64_SHIFT_TOP) | (b << B64_SHIFT_MID_HIGH);
        out.push(((pair >> BYTE_SHIFT_HIGH) & BYTE_MASK) as u8);
    } else if tail.len() == 3 {
        let a = decode_sextet(tail[0])?;
        let b = decode_sextet(tail[1])?;
        let c = decode_sextet(tail[2])?;
        if (c & ONE_PAD_LOW_MASK) != 0 {
            return Err("non-canonical trailing base64url bits".to_owned());
        }
        let triple = (a << B64_SHIFT_TOP) | (b << B64_SHIFT_MID_HIGH) | (c << B64_SHIFT_MID_LOW);
        out.push(((triple >> BYTE_SHIFT_HIGH) & BYTE_MASK) as u8);
        out.push(((triple >> BYTE_SHIFT_MID) & BYTE_MASK) as u8);
    }
    Ok(out)
}

fn decode_sextet(byte: u8) -> Result<u32, String> {
    match byte {
        b'A'..=b'Z' => Ok(u32::from(byte - b'A')),
        b'a'..=b'z' => Ok(u32::from(byte - b'a') + 26),
        b'0'..=b'9' => Ok(u32::from(byte - b'0') + 52),
        b'-' | b'+' => Ok(62),
        b'_' | b'/' => Ok(63),
        _ => Err("invalid base64url character".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed_now() -> mneme_core::Timestamp {
        mneme_core::Timestamp::from_nanos(1_700_000_050_i64 * 1_000_000_000_i64)
    }

    fn base64url_encode(input: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
        for chunk in input.chunks(3) {
            let b0 = u32::from(chunk[0]);
            let b1 = if chunk.len() > 1 {
                u32::from(chunk[1])
            } else {
                0
            };
            let b2 = if chunk.len() > 2 {
                u32::from(chunk[2])
            } else {
                0
            };
            let triple = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
            out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
            if chunk.len() > 1 {
                out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
            }
            if chunk.len() > 2 {
                out.push(TABLE[(triple & 0x3f) as usize] as char);
            }
        }
        out
    }

    #[test]
    fn verifies_valid_attenuated_and_rejects_expired_revoked_overscoped_tampered()
    -> Result<(), Box<dyn std::error::Error>> {
        let root_key = iroh::SecretKey::from_bytes(&[11_u8; 32]);
        let agent_key = iroh::SecretKey::from_bytes(&[22_u8; 32]);
        let subagent_key = iroh::SecretKey::from_bytes(&[33_u8; 32]);
        let scope_a = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "alpha")?;
        let scope_b = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "beta")?;

        let root_token = mneme_sync::CapabilityToken::grant(
            &root_key,
            mneme_sync::GrantRequest {
                vault_id: "vault-test".to_owned(),
                subject: agent_key.public(),
                scope: mneme_sync::CapabilityScope::from_scopes([
                    scope_a.clone(),
                    scope_b.clone(),
                ])?,
                authority: mneme_sync::CapabilityAuthority::SyncPush,
                issued_at_secs: 1_700_000_000,
                expires_at_secs: 1_700_000_500,
                max_delegation_depth: 2,
            },
        )?;

        let attenuated = root_token.delegate(
            &agent_key,
            mneme_sync::DelegateRequest {
                subject: subagent_key.public(),
                scope: mneme_sync::CapabilityScope::from_scopes([scope_a.clone()])?,
                authority: mneme_sync::CapabilityAuthority::ReadOnly,
                issued_at_secs: 1_700_000_010,
                expires_at_secs: 1_700_000_200,
                remaining_depth: Some(1),
            },
        )?;

        let temp = tempfile::tempdir()?;
        let rev_path = temp.path().join("revocations.json");
        mneme_sync::RevocationSet::new().save(&rev_path)?;

        let policy = Policy {
            trusted_roots: std::collections::BTreeSet::from([root_key.public()]),
            vault_id: "vault-test".to_owned(),
            revocations_path: Some(rev_path.clone()),
            requirement: Requirement::Mandatory,
            now: fixed_now,
        };

        let encoded = base64url_encode(&serde_json::to_vec(&attenuated)?);
        let presented = Presented {
            raw: encoded,
            presenter: Some(subagent_key.public().to_string()),
        };

        // 1. Valid ReadOnly on scope_a succeeds.
        assert!(
            policy
                .authorize(
                    Some(&presented),
                    &scope_a,
                    mneme_sync::CapabilityAuthority::ReadOnly
                )
                .is_ok()
        );

        // 2. Write authority rejected for ReadOnly token.
        assert!(
            policy
                .authorize(
                    Some(&presented),
                    &scope_a,
                    mneme_sync::CapabilityAuthority::SyncPush
                )
                .is_err()
        );

        // 3. Over-scoped (scope_b) rejected.
        assert!(
            policy
                .authorize(
                    Some(&presented),
                    &scope_b,
                    mneme_sync::CapabilityAuthority::ReadOnly
                )
                .is_err()
        );

        // 4. Tampered token rejected.
        let mut tampered = attenuated.clone();
        tampered.links[1].expires_at_secs = 1_700_000_499;
        let tampered_presented = Presented {
            raw: base64url_encode(&serde_json::to_vec(&tampered)?),
            presenter: None,
        };
        assert!(
            policy
                .authorize(
                    Some(&tampered_presented),
                    &scope_a,
                    mneme_sync::CapabilityAuthority::ReadOnly
                )
                .is_err()
        );

        // 5. Expired token rejected.
        let expired = mneme_sync::CapabilityToken::grant(
            &root_key,
            mneme_sync::GrantRequest {
                vault_id: "vault-test".to_owned(),
                subject: agent_key.public(),
                scope: mneme_sync::CapabilityScope::from_scopes([scope_a.clone()])?,
                authority: mneme_sync::CapabilityAuthority::ReadOnly,
                issued_at_secs: 1_700_000_000,
                expires_at_secs: 1_700_000_040,
                max_delegation_depth: 0,
            },
        )?;
        let expired_presented = Presented {
            raw: base64url_encode(&serde_json::to_vec(&expired)?),
            presenter: None,
        };
        assert!(
            policy
                .authorize(
                    Some(&expired_presented),
                    &scope_a,
                    mneme_sync::CapabilityAuthority::ReadOnly
                )
                .is_err()
        );

        // 6. Revoked token rejected live after updating revocations.json.
        let mut revocations = mneme_sync::RevocationSet::new();
        let root_id = root_token.root_id().ok_or("missing root token id")?;
        let tombstone = mneme_sync::RevocationTombstone::issue(
            &root_key,
            "vault-test",
            root_id,
            1_700_000_045,
            Some("compromised"),
        )?;
        let _ = revocations.insert(tombstone)?;
        revocations.save(&rev_path)?;
        assert!(
            policy
                .authorize(
                    Some(&presented),
                    &scope_a,
                    mneme_sync::CapabilityAuthority::ReadOnly
                )
                .is_err()
        );
        Ok(())
    }
}

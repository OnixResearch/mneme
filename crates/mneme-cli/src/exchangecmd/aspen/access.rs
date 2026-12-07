//! Who may do what on a relay socket.
//!
//! An authority reference is a public name, not a credential, so the relay
//! binds every grant to the Unix peer's kernel-reported user id
//! (`SO_PEERCRED`) as well: a request is admitted only when each reference it
//! presents names a grant for the connecting user, and then only for the
//! scopes of those presented grants that themselves permit the requested
//! operation: grants never combine into an operation–scope pair no single
//! grant issued. Exchange reads are scoped like every other operation.
//! Unauthenticated exchange (no references) exists only when the relay is
//! started with `--legacy-unauthenticated-exchange`; query RPC never admits it.
//!
//! Peer credentials come from `SO_PEERCRED`, which only Linux provides; on
//! other platforms [`peer_uid`] reports none, so every granted request is
//! refused and the relay refuses to start with grants.
//!
//! A grant is written `ref=<authority>;uid=<n|relay>;ops=<op,…>;scopes=<scope,…>`,
//! where `uid=relay` means the user the relay itself runs as and an operation
//! is an operation name or one of the groups in [`GROUPS`].

/// Every operation a grant may name.
pub(super) const OPERATIONS: [&str; 10] = [
    "put-bundle",
    "put-chunk",
    "list-bundles",
    "get-bundle",
    "get-chunk",
    "recall-lexical",
    "query-datalog",
    "dispatch-curator",
    "put-barrier",
    "get-barrier",
];

/// The exchange-envelope operations; legacy unauthenticated access covers only these.
const EXCHANGE_OPERATIONS: [&str; 5] = [
    "put-bundle",
    "put-chunk",
    "list-bundles",
    "get-bundle",
    "get-chunk",
];

/// Named operation groups a grant may use instead of single operations.
pub(super) const GROUPS: [(&str, &[&str]); 5] = [
    // A pusher reads the barriers it must prove ancestry against.
    ("push", &["put-bundle", "put-chunk", "get-barrier"]),
    ("pull", &["list-bundles", "get-bundle", "get-chunk"]),
    ("query", &["recall-lexical", "query-datalog"]),
    ("curate", &["dispatch-curator"]),
    ("barrier", &["put-barrier", "get-barrier"]),
];

const MAX_GRANTS: usize = 256;
const MAX_REFS_PER_REQUEST: usize = 32;
const MAX_REF_BYTES: usize = 256;

/// The user a grant is bound to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum GrantUser {
    /// The user the relay process runs as.
    Relay,
    Uid(u32),
}

/// One authority reference bound to a peer user, operations and scopes.
#[derive(Clone, Debug)]
pub(super) struct Grant {
    reference: String,
    user: GrantUser,
    operations: std::collections::BTreeSet<&'static str>,
    scopes: std::collections::BTreeSet<String>,
}

impl Grant {
    /// Parse `ref=…;uid=…;ops=…;scopes=…`.
    pub(super) fn parse(spec: &str) -> Result<Self, String> {
        let fields = grant_fields(spec)?;
        let field = |key: &str| {
            fields
                .get(key)
                .copied()
                .map(|text| GrantField { spec, text })
                .ok_or_else(|| format!("grant {spec:?}: missing {key}="))
        };
        let reference = valid_reference(field("ref")?.text)?.to_owned();
        let user = parse_user(field("uid")?)?;
        let operations = parse_operations(field("ops")?)?;
        let scopes = parse_scopes(field("scopes")?)?;
        // `split(',')` yields at least one item and every item was validated.
        debug_assert!(!operations.is_empty(), "a grant names an operation");
        debug_assert!(!scopes.is_empty(), "a grant names a scope");
        Ok(Self {
            reference,
            user,
            operations,
            scopes,
        })
    }

    fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "ref": self.reference,
            "uid": match self.user {
                GrantUser::Relay => serde_json::Value::from("relay"),
                GrantUser::Uid(uid) => serde_json::Value::from(uid),
            },
            "ops": self.operations,
            "scopes": self.scopes,
        })
    }
}

/// One grant field's value, with the spec it came from for diagnostics.
#[derive(Clone, Copy)]
struct GrantField<'a> {
    spec: &'a str,
    text: &'a str,
}

impl GrantField<'_> {
    fn quoted_error(self, detail: impl std::fmt::Display) -> String {
        format!("grant {:?}: {detail}", self.spec)
    }
}

/// The `key=value` fields of a grant spec, each name at most once.
fn grant_fields(spec: &str) -> Result<std::collections::BTreeMap<&str, &str>, String> {
    let mut fields = std::collections::BTreeMap::new();
    for part in spec.split(';') {
        let (key, value) = part
            .split_once('=')
            .ok_or_else(|| format!("grant {spec:?}: {part:?} is not key=value"))?;
        if !matches!(key, "ref" | "uid" | "ops" | "scopes") {
            return Err(format!("grant {spec:?}: unknown key {key:?}"));
        }
        if fields.insert(key, value).is_some() {
            return Err(format!("grant {spec:?}: key {key:?} appears twice"));
        }
    }
    Ok(fields)
}

fn parse_user(field: GrantField<'_>) -> Result<GrantUser, String> {
    match field.text {
        "relay" => Ok(GrantUser::Relay),
        other => other
            .parse::<u32>()
            .map(GrantUser::Uid)
            .map_err(|_| field.quoted_error("uid must be a number or `relay`")),
    }
}

fn parse_operations(
    field: GrantField<'_>,
) -> Result<std::collections::BTreeSet<&'static str>, String> {
    let mut operations = std::collections::BTreeSet::new();
    for name in field.text.split(',') {
        if let Some((_, members)) = GROUPS.iter().find(|(group, _)| *group == name) {
            operations.extend(members.iter().copied());
        } else if let Some(operation) = OPERATIONS.iter().find(|operation| **operation == name) {
            operations.insert(*operation);
        } else {
            return Err(field.quoted_error(format!("unknown operation {name:?}")));
        }
    }
    Ok(operations)
}

fn parse_scopes(field: GrantField<'_>) -> Result<std::collections::BTreeSet<String>, String> {
    field
        .text
        .split(',')
        .map(|text| {
            crate::parse_scope_id(text)
                .map(|scope| scope.to_string())
                .map_err(|error| field.quoted_error(error))
        })
        .collect()
}

/// An authority reference: printable, bounded, and free of grant separators.
pub(super) fn valid_reference(reference: &str) -> Result<&str, String> {
    let is_valid = !reference.trim().is_empty()
        && reference.len() <= MAX_REF_BYTES
        && !reference
            .chars()
            .any(|character| character.is_control() || matches!(character, ';' | ','));
    if !is_valid {
        return Err(format!(
            "authority ref {reference:?} must be non-empty printable text of at most {MAX_REF_BYTES} bytes without ';' or ','"
        ));
    }
    Ok(reference)
}

/// The relay's grants and whether unauthenticated exchange is allowed.
pub(super) struct Policy {
    grants: std::collections::BTreeMap<String, Grant>,
    relay_uid: u32,
    legacy_exchange: bool,
}

/// What one admitted request may touch.
#[derive(Debug)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum Admission {
    /// Unauthenticated legacy exchange: every scope.
    Legacy,
    /// The union of the presented grants' scopes.
    Scoped(std::collections::BTreeSet<String>),
}

impl Admission {
    pub(super) fn permits(&self, scope: &str) -> bool {
        match self {
            Self::Legacy => true,
            Self::Scoped(scopes) => scopes.contains(scope),
        }
    }

    /// Whether every one of `scopes` is permitted (and there is at least one).
    pub(super) fn permits_all<'a>(&self, mut scopes: impl Iterator<Item = &'a str>) -> bool {
        let mut has_any = false;
        let is_all_permitted = scopes.all(|scope| {
            has_any = true;
            self.permits(scope)
        });
        has_any && is_all_permitted
    }

    pub(super) fn require(&self, scope: &str) -> Result<(), String> {
        if self.permits(scope) {
            return Ok(());
        }
        Err(format!("scope {scope} is not granted to this peer"))
    }
}

impl Policy {
    pub(super) fn new(specs: &[String], legacy_exchange: bool) -> Result<Self, String> {
        let grants = parse_grants(specs)?;
        Ok(Self {
            grants,
            relay_uid: rustix::process::getuid().as_raw(),
            legacy_exchange,
        })
    }

    pub(super) fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "grants": self.grants.values().map(Grant::json).collect::<Vec<_>>(),
            "legacyUnauthenticatedExchange": self.legacy_exchange,
        })
    }

    pub(super) fn has_grants(&self) -> bool {
        !self.grants.is_empty()
    }

    fn user_matches(&self, user: GrantUser, peer_uid: u32) -> bool {
        match user {
            GrantUser::Relay => peer_uid == self.relay_uid,
            GrantUser::Uid(uid) => peer_uid == uid,
        }
    }

    /// Admit `operation` for a peer presenting `refs`.
    ///
    /// Every presented reference must be granted to the peer's user; the
    /// admitted scopes are those of the presented grants that permit
    /// `operation`, so a read-only grant in one scope never lends its scope to
    /// another grant's write.
    pub(super) fn authorize(
        &self,
        peer_uid: Option<u32>,
        refs: &[String],
        operation: &str,
    ) -> Result<Admission, String> {
        if refs.is_empty() {
            return self.admit_legacy(operation);
        }
        check_ref_count(refs)?;
        let peer_uid =
            peer_uid.ok_or_else(|| "peer credentials are unavailable on this socket".to_owned())?;
        let (scopes, is_permitted) = self.scopes_for(peer_uid, refs, operation)?;
        if !is_permitted {
            return Err(format!("operation {operation} is not granted to this peer"));
        }
        Ok(Admission::Scoped(scopes))
    }

    /// Admit a request that presents no references, if the relay allows it.
    fn admit_legacy(&self, operation: &str) -> Result<Admission, String> {
        if self.legacy_exchange && EXCHANGE_OPERATIONS.contains(&operation) {
            return Ok(Admission::Legacy);
        }
        if self.grants.is_empty() {
            return Err(format!(
                "this relay has no grants; {operation} needs an authority grant"
            ));
        }
        Err("missing authorityRefs".to_owned())
    }

    /// The union of the presented grants' scopes, and whether any of them
    /// permits `operation` at all.
    fn scopes_for(
        &self,
        peer_uid: u32,
        refs: &[String],
        operation: &str,
    ) -> Result<(std::collections::BTreeSet<String>, bool), String> {
        let mut scopes = std::collections::BTreeSet::new();
        let mut is_permitted = false;
        for reference in refs {
            let grant = self
                .grants
                .get(reference)
                .filter(|grant| self.user_matches(grant.user, peer_uid))
                .ok_or_else(|| {
                    format!("authority ref {reference:?} is not granted to this peer")
                })?;
            if grant.operations.contains(operation) {
                is_permitted = true;
                scopes.extend(grant.scopes.iter().cloned());
            }
        }
        Ok((scopes, is_permitted))
    }
}

/// Parse every configured grant, refusing more than [`MAX_GRANTS`] or a
/// reference granted twice.
fn parse_grants(specs: &[String]) -> Result<std::collections::BTreeMap<String, Grant>, String> {
    let too_many = || format!("at most {MAX_GRANTS} grants may be configured");
    if specs.len() > MAX_GRANTS {
        return Err(too_many());
    }
    let mut grants = std::collections::BTreeMap::new();
    for spec in specs {
        if grants.len() >= MAX_GRANTS {
            return Err(too_many());
        }
        let grant = Grant::parse(spec)?;
        if grants.contains_key(&grant.reference) {
            return Err(format!(
                "authority ref {:?} is granted twice",
                grant.reference
            ));
        }
        grants.insert(grant.reference.clone(), grant);
    }
    // Every spec parsed into its own reference: duplicates were refused.
    debug_assert_eq!(grants.len(), specs.len());
    debug_assert!(grants.len() <= MAX_GRANTS);
    Ok(grants)
}

/// Refuse a request presenting more references than one request may carry.
fn check_ref_count(refs: &[String]) -> Result<(), String> {
    if refs.len() > MAX_REFS_PER_REQUEST {
        return Err(format!(
            "request carries {} authorityRefs, exceeding limit {MAX_REFS_PER_REQUEST}",
            refs.len()
        ));
    }
    Ok(())
}

/// The connecting peer's user id, from the kernel (`SO_PEERCRED`).
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(super) fn peer_uid(stream: &std::os::unix::net::UnixStream) -> Option<u32> {
    match rustix::net::sockopt::socket_peercred(stream) {
        Ok(credentials) => Some(credentials.uid.as_raw()),
        Err(error) => {
            eprintln!("aspen relay: peer credentials: {error}");
            None
        }
    }
}

/// No kernel peer credentials on this platform: grants can never match.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub(super) fn peer_uid(_stream: &std::os::unix::net::UnixStream) -> Option<u32> {
    None
}

/// Whether this platform reports peer credentials at all.
pub(super) const PEER_CREDENTIALS_SUPPORTED: bool =
    cfg!(any(target_os = "linux", target_os = "android"));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grants_bind_references_to_users_operations_and_scopes() -> Result<(), String> {
        let me = rustix::process::getuid().as_raw();
        let other = me.wrapping_add(1);
        let policy = Policy::new(
            &[
                "ref=ucan:read;uid=relay;ops=query,pull;scopes=project:lab".to_owned(),
                format!("ref=ucan:elsewhere;uid={other};ops=barrier;scopes=project:lab"),
            ],
            false,
        )?;
        let read = vec!["ucan:read".to_owned()];
        assert!(matches!(
            policy.authorize(Some(me), &read, "recall-lexical"),
            Ok(Admission::Scoped(_))
        ));
        assert!(policy.authorize(Some(me), &read, "put-barrier").is_err());
        assert!(
            policy
                .authorize(Some(other), &read, "recall-lexical")
                .is_err()
        );
        assert!(policy.authorize(None, &read, "recall-lexical").is_err());
        let foreign = vec!["ucan:elsewhere".to_owned()];
        assert!(policy.authorize(Some(me), &foreign, "put-barrier").is_err());
        assert!(
            policy
                .authorize(Some(other), &foreign, "put-barrier")
                .is_ok()
        );
        assert!(policy.authorize(Some(me), &[], "list-bundles").is_err());
        let access = policy.authorize(Some(me), &read, "get-bundle")?;
        assert!(access.permits("project:lab"));
        assert!(!access.permits("project:other"));
        assert!(!access.permits_all(std::iter::empty()));
        Ok(())
    }

    #[test]
    fn presented_grants_never_combine_into_an_unissued_operation_scope_pair() -> Result<(), String>
    {
        let policy = Policy::new(
            &[
                "ref=ucan:read-lab;uid=relay;ops=pull;scopes=project:lab".to_owned(),
                "ref=ucan:write-notes;uid=relay;ops=push,barrier;scopes=project:notes".to_owned(),
            ],
            false,
        )?;
        let me = rustix::process::getuid().as_raw();
        let both = vec!["ucan:read-lab".to_owned(), "ucan:write-notes".to_owned()];
        let write = policy.authorize(Some(me), &both, "put-bundle")?;
        assert!(write.permits("project:notes"));
        assert!(!write.permits("project:lab"), "{write:?}");
        let barrier = policy.authorize(Some(me), &both, "put-barrier")?;
        assert!(!barrier.permits("project:lab"), "{barrier:?}");
        let read = policy.authorize(Some(me), &both, "get-bundle")?;
        assert!(read.permits("project:lab"));
        assert!(!read.permits("project:notes"), "{read:?}");
        assert!(
            policy
                .authorize(Some(me), &["ucan:read-lab".to_owned()], "put-bundle")
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn legacy_exchange_is_explicit_and_never_covers_query_rpc() -> Result<(), String> {
        let legacy = Policy::new(&[], true)?;
        assert!(matches!(
            legacy.authorize(None, &[], "list-bundles"),
            Ok(Admission::Legacy)
        ));
        assert!(legacy.authorize(None, &[], "recall-lexical").is_err());
        let closed = Policy::new(&[], false)?;
        assert!(closed.authorize(None, &[], "list-bundles").is_err());
        Ok(())
    }

    #[test]
    fn malformed_grants_are_refused() {
        for spec in [
            "ref=a;uid=relay;ops=query",
            "ref=a;uid=relay;ops=query;scopes=project:lab;extra=1",
            "ref=a;uid=root;ops=query;scopes=project:lab",
            "ref=a;uid=relay;ops=drop-all;scopes=project:lab",
            "ref=a;uid=relay;ops=query;scopes=nonsense",
            "ref=a;ref=b;uid=relay;ops=query;scopes=project:lab",
        ] {
            assert!(Grant::parse(spec).is_err(), "{spec}");
        }
        assert!(
            Policy::new(
                &[
                    "ref=a;uid=relay;ops=query;scopes=project:lab".to_owned(),
                    "ref=a;uid=relay;ops=pull;scopes=project:lab".to_owned(),
                ],
                false
            )
            .is_err()
        );
    }
}

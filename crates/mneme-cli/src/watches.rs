//! Prospective memory DBSP watch polling, deterministic notification
//! serialization, and typed MCP tool execution (`mneme_watch_poll`).
//!
//! Shared by the `mneme watch poll` CLI subcommand, `mneme agent mcp` (stdio),
//! and the persistent `mnemed` daemon (`Unix` / `HTTP` / `Iroh` MCP).
//! Every watch is backed by [`mneme_datalog::WatchRegistry`] over single-scope
//! standing DBSP/Z-set IVM views with hard row/fuel/delta/byte caps and
//! erasure-generation fencing (zero forgotten-content leakage).

/// Default maximum materialized rows allowed per watch view.
pub const DEFAULT_MAX_ROWS: u64 = mneme_datalog::DEFAULT_MAX_ROWS_PER_WATCH;
/// Hard ceiling on materialized rows allowed per watch view.
pub const MAX_ROWS_CAP: u64 = mneme_datalog::DEFAULT_MAX_ROWS_PER_WATCH;
/// Default maximum work/fuel charged per advancement step.
pub const DEFAULT_MAX_FUEL: u64 = mneme_datalog::DEFAULT_MAX_FUEL_PER_STEP;
/// Hard ceiling on work/fuel charged per advancement step.
pub const MAX_FUEL_CAP: u64 = mneme_datalog::DEFAULT_MAX_FUEL_PER_STEP;
/// Default maximum delta tuples emitted per watch notification.
pub const DEFAULT_MAX_DELTA_TUPLES: u32 = mneme_datalog::DEFAULT_MAX_DELTA_TUPLES_PER_NOTIFICATION;
/// Hard ceiling on delta tuples emitted per watch notification.
pub const MAX_DELTA_TUPLES_CAP: u32 = mneme_datalog::DEFAULT_MAX_DELTA_TUPLES_PER_NOTIFICATION;
/// Maximum UTF-8 byte length for request IDs.
pub const MAX_KEY_BYTES: u32 = 256;
/// Maximum UTF-8 byte length for entity filter values (`RecordId` hex or entity type symbol).
pub const MAX_ENTITY_FILTER_BYTES: u32 = 128;
/// Maximum serialized byte size of one MCP watch poll response.
pub const MAX_MCP_RESPONSE_BYTES: u64 = 262_144;

const WATCH_SCHEMA_VERSION: u32 = 3;
const ENTITY_ARITY: usize = 3;
const TARGET_PLAYBOOK_INVALIDATION: &str = "stale_playbook";
const TARGET_CONFLICT: &str = "epistemic_conflict";
const TARGET_ENTITY_TOUCH: &str = "watched_entity";
const MAX_CACHED_WATCHES: u32 = 64;
const MAX_CACHED_WATCHES_PER_SCOPE: u32 = 16;

/// Supported built-in prospective memory watch kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum WatchKind {
    PlaybookInvalidation,
    Conflict,
    EntityTouch,
}

impl WatchKind {
    /// Canonical lowercase CLI/MCP symbol.
    pub const fn as_str(self) -> &'static str {
        match self {
            WatchKind::PlaybookInvalidation => "playbook-invalidation",
            WatchKind::Conflict => "conflict",
            WatchKind::EntityTouch => "entity-touch",
        }
    }

    /// Parse a canonical watch kind string.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "playbook-invalidation" => Some(WatchKind::PlaybookInvalidation),
            "conflict" => Some(WatchKind::Conflict),
            "entity-touch" => Some(WatchKind::EntityTouch),
            _ => None,
        }
    }

    /// Target Datalog relation watched by this kind.
    pub const fn target_relation(self) -> &'static str {
        match self {
            WatchKind::PlaybookInvalidation => TARGET_PLAYBOOK_INVALIDATION,
            WatchKind::Conflict => TARGET_CONFLICT,
            WatchKind::EntityTouch => TARGET_ENTITY_TOUCH,
        }
    }
}

/// Optional target filter for `entity-touch` watches.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum EntityFilter {
    /// Watch all entities in the authorized scope.
    All,
    /// Watch touches to one exact entity `RecordId` in the authorized scope.
    RecordId(mneme_core::RecordId),
    /// Watch touches to entities of one specific `entity-type` symbol.
    EntityType(String),
}

impl EntityFilter {
    /// Parse an optional CLI `--entity` / MCP `entity_id` string.
    pub fn parse(raw: Option<&str>) -> Result<Self, WatchError> {
        let Some(text) = raw else {
            return Ok(EntityFilter::All);
        };
        let trimmed = text.trim();
        let max_len = usize::try_from(MAX_ENTITY_FILTER_BYTES)
            .map_err(|_| WatchError::InvalidInput("entity filter limit out of range".to_owned()))?;
        if trimmed.is_empty()
            || trimmed != text
            || trimmed.len() > max_len
            || trimmed
                .chars()
                .any(|ch| ch.is_whitespace() || ch.is_control())
        {
            return Err(WatchError::InvalidInput(format!(
                "entity filter must be non-empty, trimmed, at most {MAX_ENTITY_FILTER_BYTES} bytes, and contain no whitespace or control characters"
            )));
        }
        if let Ok(record_id) = mneme_core::RecordId::from_hex(trimmed) {
            return Ok(EntityFilter::RecordId(record_id));
        }
        Ok(EntityFilter::EntityType(trimmed.to_owned()))
    }

    /// Canonical string representation for serialization and subscription keys.
    pub fn label(&self) -> Option<String> {
        match self {
            EntityFilter::All => None,
            EntityFilter::RecordId(id) => Some(id.to_hex()),
            EntityFilter::EntityType(entity_type) => Some(entity_type.clone()),
        }
    }
}

/// Structured error returned by prospective memory watch polling.
#[derive(Debug)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum WatchError {
    InvalidInput(String),
    Denied(String),
    Limit(String),
    Watch(mneme_datalog::WatchError),
    Store(mneme_store::Failure),
}

impl std::fmt::Display for WatchError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WatchError::InvalidInput(msg) | WatchError::Denied(msg) | WatchError::Limit(msg) => {
                formatter.write_str(msg)
            }
            WatchError::Watch(err) => write!(formatter, "{err}"),
            WatchError::Store(err) => write!(formatter, "{err}"),
        }
    }
}

impl WatchError {
    /// Convert into a typed API error preserving fail-closed error classes.
    pub fn into_api_error(self) -> mneme_api::ApiError {
        match self {
            WatchError::InvalidInput(msg) => mneme_api::ApiError::invalid(msg),
            WatchError::Denied(msg) => {
                mneme_api::ApiError::new(mneme_api::ApiErrorCode::Denied, msg)
            }
            WatchError::Limit(msg) => mneme_api::ApiError::new(mneme_api::ApiErrorCode::Limit, msg),
            WatchError::Store(err) => mneme_api::ApiError::from_store(err),
            WatchError::Watch(err) => match err {
                mneme_datalog::WatchError::UnauthorizedScope { .. } => {
                    mneme_api::ApiError::denied()
                }
                mneme_datalog::WatchError::SubscriptionLimitExceeded { message }
                | mneme_datalog::WatchError::ProgramLimitExceeded { message }
                | mneme_datalog::WatchError::ResourceLimitExceeded { message } => {
                    mneme_api::ApiError::new(mneme_api::ApiErrorCode::Limit, message)
                }
                mneme_datalog::WatchError::Store(store_err) => {
                    mneme_api::ApiError::from_store(store_err)
                }
                mneme_datalog::WatchError::Datalog(mneme_datalog::Error::LimitExceeded(msg)) => {
                    mneme_api::ApiError::new(mneme_api::ApiErrorCode::Limit, msg)
                }
                mneme_datalog::WatchError::Datalog(mneme_datalog::Error::Store(store_err)) => {
                    mneme_api::ApiError::from_store(store_err)
                }
                other => mneme_api::ApiError::invalid(other.to_string()),
            },
        }
    }
}

/// Request to poll one bounded, scope-isolated prospective memory watch.
#[derive(Clone, Debug)]
pub struct PollRequest {
    pub scope: mneme_core::ScopeId,
    pub kind: WatchKind,
    pub since_revision: Option<mneme_core::WorkspaceRevisionId>,
    pub entity_filter: EntityFilter,
    pub max_rows: u64,
    pub max_fuel: u64,
    pub max_delta_tuples: u32,
}

/// Deterministic output of polling a prospective memory watch to workspace head.
#[derive(Clone, Debug)]
pub struct PollOutput {
    pub scope: mneme_core::ScopeId,
    pub kind: WatchKind,
    pub entity_filter: EntityFilter,
    pub since_revision: Option<mneme_core::WorkspaceRevisionId>,
    pub cursor_revision: mneme_core::WorkspaceRevisionId,
    pub erasure_generation: u64,
    pub notifications: Vec<mneme_datalog::WatchNotification>,
}

/// Bounded in-process cache of warm [`mneme_datalog::WatchRegistry`] subscriptions
/// used by long-lived servers (`mnemed`) for `O(Delta)` advancement and erasure
/// barrier fencing across polls.
pub struct WatchCache {
    registry: mneme_datalog::WatchRegistry,
    cursors: std::collections::BTreeMap<String, CachedCursor>,
    clock: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CachedCursor {
    scope: mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    max_rows: u64,
    max_fuel: u64,
    max_delta_tuples: u32,
    last_used: u64,
}

impl Default for WatchCache {
    fn default() -> Self {
        Self::new()
    }
}

impl WatchCache {
    /// Construct an empty bounded watch cache.
    pub fn new() -> Self {
        Self {
            registry: mneme_datalog::WatchRegistry::new(Self::limits()),
            cursors: std::collections::BTreeMap::new(),
            clock: 0,
        }
    }

    fn limits() -> mneme_datalog::WatchRegistryLimits {
        mneme_datalog::WatchRegistryLimits {
            max_subscriptions_per_scope: MAX_CACHED_WATCHES_PER_SCOPE,
            max_total_subscriptions: MAX_CACHED_WATCHES,
            ..mneme_datalog::WatchRegistryLimits::default()
        }
    }

    /// Drop every cached standing view and cursor (e.g. on pending restore or custody loss).
    pub fn clear(&mut self) {
        self.registry = mneme_datalog::WatchRegistry::new(Self::limits());
        self.cursors.clear();
    }

    /// Evict one cached subscription key (e.g. if a custody retry invalidated a poll).
    pub fn evict(&mut self, request: &PollRequest) {
        let sub_id = subscription_id(request);
        let _removed = self.registry.unregister(&sub_id);
        let _cursor = self.cursors.remove(&sub_id);
    }

    /// Poll one watch, reusing the warm standing DBSP view when `since_revision`
    /// matches the cached cursor, or falling back to a fresh `WatchRegistry`
    /// evaluation and priming the cache at current head.
    pub fn poll(
        &mut self,
        workspace: &mut mneme_store::Workspace,
        request: &PollRequest,
    ) -> Result<PollOutput, WatchError> {
        validate_poll_request(request)?;
        let sub_id = subscription_id(request);
        let access = mneme_memory::Access::scopes([request.scope.clone()]);
        let head = workspace.current_revision().map_err(WatchError::Store)?;
        let generation = workspace
            .eligibility_generation()
            .map_err(WatchError::Store)?;

        let warm_match = self.cursors.get(&sub_id).is_some_and(|cursor| {
            request.since_revision == Some(cursor.revision)
                && cursor.max_rows == request.max_rows
                && cursor.max_fuel == request.max_fuel
                && cursor.max_delta_tuples == request.max_delta_tuples
        });

        if warm_match {
            let notification =
                match self
                    .registry
                    .advance_subscription(workspace, &access, &sub_id, Some(head))
                {
                    Ok(notif) => notif,
                    Err(err) => {
                        let _ = self.registry.unregister(&sub_id);
                        let _ = self.cursors.remove(&sub_id);
                        return Err(WatchError::Watch(err));
                    }
                };
            self.clock = self.clock.saturating_add(1);
            if let Some(cursor) = self.cursors.get_mut(&sub_id) {
                cursor.revision = head;
                cursor.last_used = self.clock;
            }
            return Ok(PollOutput {
                scope: request.scope.clone(),
                kind: request.kind,
                entity_filter: request.entity_filter.clone(),
                since_revision: request.since_revision,
                cursor_revision: head,
                erasure_generation: generation,
                notifications: notification.into_iter().collect(),
            });
        }

        let output = poll_watch(workspace, request)?;
        self.prime_at_head(workspace, &access, request, &sub_id);
        Ok(output)
    }

    fn prime_at_head(
        &mut self,
        workspace: &mut mneme_store::Workspace,
        access: &mneme_memory::Access,
        request: &PollRequest,
        sub_id: &str,
    ) {
        let _ = self.registry.unregister(sub_id);
        let _ = self.cursors.remove(sub_id);
        self.evict_if_full(&request.scope);
        let subscription = build_subscription(request, sub_id.to_owned());
        if let Ok(state) = self.registry.register(workspace, access, subscription) {
            self.clock = self.clock.saturating_add(1);
            self.cursors.insert(
                sub_id.to_owned(),
                CachedCursor {
                    scope: request.scope.clone(),
                    revision: state.revision,
                    max_rows: request.max_rows,
                    max_fuel: request.max_fuel,
                    max_delta_tuples: request.max_delta_tuples,
                    last_used: self.clock,
                },
            );
        }
    }

    fn evict_if_full(&mut self, scope: &mneme_core::ScopeId) {
        while self.registry.scope_subscription_count(scope) >= MAX_CACHED_WATCHES_PER_SCOPE {
            let oldest = self
                .cursors
                .iter()
                .filter(|(_, cursor)| cursor.scope == *scope)
                .min_by_key(|(_, cursor)| cursor.last_used)
                .map(|(id, _)| id.clone());
            let Some(victim) = oldest else {
                break;
            };
            let _ = self.registry.unregister(&victim);
            let _ = self.cursors.remove(&victim);
        }
        while self.registry.subscription_count() >= MAX_CACHED_WATCHES {
            let oldest = self
                .cursors
                .iter()
                .min_by_key(|(_, cursor)| cursor.last_used)
                .map(|(id, _)| id.clone());
            let Some(victim) = oldest else {
                break;
            };
            let _ = self.registry.unregister(&victim);
            let _ = self.cursors.remove(&victim);
        }
    }
}

/// Evaluate one bounded, scope-isolated watch delta from `since_revision` (or
/// workspace genesis baseline when omitted) to current head using
/// [`mneme_datalog::WatchRegistry`].
pub fn poll_watch(
    workspace: &mut mneme_store::Workspace,
    request: &PollRequest,
) -> Result<PollOutput, WatchError> {
    validate_poll_request(request)?;
    let head = workspace.current_revision().map_err(WatchError::Store)?;
    let genesis = workspace.genesis_revision().map_err(WatchError::Store)?;
    let generation = workspace
        .eligibility_generation()
        .map_err(WatchError::Store)?;
    let baseline = request.since_revision.unwrap_or(genesis);

    let sub_id = subscription_id(request);
    let access = mneme_memory::Access::scopes([request.scope.clone()]);
    let mut registry =
        mneme_datalog::WatchRegistry::new(mneme_datalog::WatchRegistryLimits::default());
    let subscription = build_subscription(request, sub_id.clone());
    let _initial = registry
        .register(workspace, &access, subscription)
        .map_err(WatchError::Watch)?;

    let notification = if baseline == head {
        None
    } else {
        let _primed = registry
            .advance_subscription(workspace, &access, &sub_id, Some(baseline))
            .map_err(WatchError::Watch)?;
        registry
            .advance_subscription(workspace, &access, &sub_id, Some(head))
            .map_err(WatchError::Watch)?
    };

    Ok(PollOutput {
        scope: request.scope.clone(),
        kind: request.kind,
        entity_filter: request.entity_filter.clone(),
        since_revision: request.since_revision,
        cursor_revision: head,
        erasure_generation: generation,
        notifications: notification.into_iter().collect(),
    })
}

/// Serialize one [`mneme_datalog::WatchNotification`] as deterministic JSON.
pub fn notification_json(notification: &mneme_datalog::WatchNotification) -> serde_json::Value {
    let added: Vec<Vec<serde_json::Value>> = notification
        .delta
        .added
        .iter()
        .map(|tuple| tuple.iter().map(term_json).collect())
        .collect();
    let removed: Vec<Vec<serde_json::Value>> = notification
        .delta
        .removed
        .iter()
        .map(|tuple| tuple.iter().map(term_json).collect())
        .collect();
    serde_json::json!({
        "subscriptionId": notification.subscription_id,
        "subscriptionName": notification.subscription_name,
        "scope": notification.scope.to_string(),
        "targetRelation": notification.target_relation,
        "revision": notification.revision.to_hex(),
        "erasureGeneration": notification.erasure_generation,
        "refresh": refresh_name(notification.refresh),
        "work": notification.work,
        "delta": {
            "added": added,
            "removed": removed,
            "truncated": notification.delta.truncated,
            "omittedAdded": notification.delta.omitted_added,
            "omittedRemoved": notification.delta.omitted_removed,
            "erasureFenced": notification.delta.erasure_fenced,
            "fencedRetractions": notification.delta.fenced_retractions,
        }
    })
}

/// Serialize one [`PollOutput`] as deterministic structured JSON.
pub fn poll_json(output: &PollOutput) -> serde_json::Value {
    let notifications: Vec<serde_json::Value> =
        output.notifications.iter().map(notification_json).collect();
    serde_json::json!({
        "scope": output.scope.to_string(),
        "kind": output.kind.as_str(),
        "targetRelation": output.kind.target_relation(),
        "entityFilter": output.entity_filter.label(),
        "sinceRevision": output.since_revision.map(mneme_core::WorkspaceRevisionId::to_hex),
        "cursorRevision": output.cursor_revision.to_hex(),
        "erasureGeneration": output.erasure_generation,
        "notificationCount": slice_count(&output.notifications),
        "notifications": notifications,
    })
}

fn validate_poll_request(request: &PollRequest) -> Result<(), WatchError> {
    if request.kind != WatchKind::EntityTouch && request.entity_filter != EntityFilter::All {
        return Err(WatchError::InvalidInput(
            "entity filter is only supported for kind=entity-touch".to_owned(),
        ));
    }
    if request.max_rows == 0 || request.max_rows > MAX_ROWS_CAP {
        return Err(WatchError::Limit(format!(
            "max_rows must be between 1 and {MAX_ROWS_CAP}"
        )));
    }
    if request.max_fuel == 0 || request.max_fuel > MAX_FUEL_CAP {
        return Err(WatchError::Limit(format!(
            "max_fuel must be between 1 and {MAX_FUEL_CAP}"
        )));
    }
    if request.max_delta_tuples == 0 || request.max_delta_tuples > MAX_DELTA_TUPLES_CAP {
        return Err(WatchError::Limit(format!(
            "max_delta_tuples must be between 1 and {MAX_DELTA_TUPLES_CAP}"
        )));
    }
    Ok(())
}

fn subscription_id(request: &PollRequest) -> String {
    let mut material = Vec::new();
    material.extend_from_slice(b"mneme.watch.sub.v1\0");
    material.extend_from_slice(request.scope.to_string().as_bytes());
    material.push(0);
    material.extend_from_slice(request.kind.as_str().as_bytes());
    material.push(0);
    if let Some(filter) = request.entity_filter.label() {
        material.extend_from_slice(filter.as_bytes());
    }
    let hex = mneme_core::ContentDigest::of_source_bytes(&material).to_hex();
    format!("watch-{}-{}", request.kind.as_str(), &hex[..16])
}

fn build_subscription(request: &PollRequest, id: String) -> mneme_datalog::WatchSubscription {
    let (name, bundle) = match request.kind {
        WatchKind::PlaybookInvalidation => (
            "Playbook invalidation watch".to_owned(),
            mneme_datalog::playbook_invalidation_watch_bundle("watch-playbook-invalidation"),
        ),
        WatchKind::Conflict => (
            "Epistemic conflict watch".to_owned(),
            mneme_datalog::conflict_watch_bundle("watch-conflict"),
        ),
        WatchKind::EntityTouch => match &request.entity_filter {
            EntityFilter::EntityType(entity_type) => (
                format!("Entity touch watch ({entity_type})"),
                mneme_datalog::entity_touch_watch_bundle("watch-entity-touch", entity_type.clone()),
            ),
            EntityFilter::RecordId(record_id) => (
                format!("Entity touch watch ({})", record_id.to_hex()),
                entity_id_touch_watch_bundle("watch-entity-touch-id", *record_id),
            ),
            EntityFilter::All => (
                "Entity touch watch (all)".to_owned(),
                all_entities_touch_watch_bundle("watch-entity-touch-all"),
            ),
        },
    };
    mneme_datalog::WatchSubscription {
        id,
        scope: request.scope.clone(),
        name,
        bundle,
        target_relation: request.kind.target_relation().to_owned(),
        max_rows: request.max_rows,
        max_fuel: request.max_fuel,
        max_delta_tuples: request.max_delta_tuples,
    }
}

fn entity_id_touch_watch_bundle(
    id: impl Into<String>,
    record_id: mneme_core::RecordId,
) -> mneme_datalog::RuleBundle {
    mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: id.into(),
        version: "1".to_owned(),
        schema_version: WATCH_SCHEMA_VERSION,
        base_predicates: std::collections::BTreeMap::from([("entity".to_owned(), ENTITY_ARITY)]),
        complete_predicates: std::collections::BTreeSet::from(["entity".to_owned()]),
        rules: vec![mneme_datalog::Rule::new(
            "watch_entity_touch_by_id",
            mneme_datalog::Atom::new(
                TARGET_ENTITY_TOUCH,
                vec![
                    mneme_datalog::Term::var("e"),
                    mneme_datalog::Term::var("label"),
                ],
            ),
            vec![
                mneme_datalog::Literal::Positive(mneme_datalog::Atom::new(
                    "entity",
                    vec![
                        mneme_datalog::Term::var("e"),
                        mneme_datalog::Term::var("entity_type"),
                        mneme_datalog::Term::var("label"),
                    ],
                )),
                mneme_datalog::Literal::Compare {
                    op: mneme_datalog::CompareOp::Eq,
                    left: mneme_datalog::Term::var("e"),
                    right: mneme_datalog::Term::constant(record_id.to_value()),
                },
            ],
        )],
    })
}

fn all_entities_touch_watch_bundle(id: impl Into<String>) -> mneme_datalog::RuleBundle {
    mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: id.into(),
        version: "1".to_owned(),
        schema_version: WATCH_SCHEMA_VERSION,
        base_predicates: std::collections::BTreeMap::from([("entity".to_owned(), ENTITY_ARITY)]),
        complete_predicates: std::collections::BTreeSet::from(["entity".to_owned()]),
        rules: vec![mneme_datalog::Rule::new(
            "watch_entity_touch_all",
            mneme_datalog::Atom::new(
                TARGET_ENTITY_TOUCH,
                vec![
                    mneme_datalog::Term::var("e"),
                    mneme_datalog::Term::var("label"),
                ],
            ),
            vec![mneme_datalog::Literal::Positive(mneme_datalog::Atom::new(
                "entity",
                vec![
                    mneme_datalog::Term::var("e"),
                    mneme_datalog::Term::var("entity_type"),
                    mneme_datalog::Term::var("label"),
                ],
            ))],
        )],
    })
}

const fn refresh_name(refresh: mneme_datalog::StandingViewRefresh) -> &'static str {
    match refresh {
        mneme_datalog::StandingViewRefresh::Reused => "reused",
        mneme_datalog::StandingViewRefresh::Advanced => "advanced",
        mneme_datalog::StandingViewRefresh::Rebuilt => "rebuilt",
    }
}

fn term_json(value: &mneme_core::Value) -> serde_json::Value {
    let root = mneme_core::Path::root();
    if let Ok(record_id) = mneme_core::RecordId::from_value(value, &root) {
        return serde_json::Value::String(record_id.to_hex());
    }
    if let Ok(revision_id) = mneme_core::RevisionId::from_value(value, &root) {
        return serde_json::Value::String(revision_id.to_hex());
    }
    if let Ok(ws_rev) = mneme_core::WorkspaceRevisionId::from_value(value, &root) {
        return serde_json::Value::String(ws_rev.to_hex());
    }
    if let Some(num) = value.as_integer() {
        return num
            .to_i64()
            .map(serde_json::Value::from)
            .unwrap_or_else(|| serde_json::Value::String(num.to_string()));
    }
    match value {
        mneme_core::Value::Boolean(flag) => serde_json::Value::Bool(*flag),
        mneme_core::Value::String(text) => serde_json::Value::String(text.clone()),
        mneme_core::Value::Symbol(sym) => serde_json::Value::String(sym.as_str().to_owned()),
        other => {
            let encoded = mneme_core::encode_document_string(other);
            serde_json::from_str(&encoded).unwrap_or(serde_json::Value::String(encoded))
        }
    }
}

fn slice_count<T>(items: &[T]) -> u64 {
    let mut count = 0_u64;
    for _ in items {
        count = count.saturating_add(1);
    }
    count
}

/// Typed MCP tool schema, strict argument parsing, and scope-isolated
/// execution for prospective memory watches (`mneme_watch_poll`).
///
/// Shared by both `mneme agent mcp` (stdio) and `mnemed` (Unix/HTTP/Iroh MCP).
pub mod mcp {
    use super::{
        DEFAULT_MAX_DELTA_TUPLES, DEFAULT_MAX_FUEL, DEFAULT_MAX_ROWS, EntityFilter,
        MAX_DELTA_TUPLES_CAP, MAX_ENTITY_FILTER_BYTES, MAX_FUEL_CAP, MAX_KEY_BYTES,
        MAX_MCP_RESPONSE_BYTES, MAX_ROWS_CAP, PollRequest, WatchCache, WatchError, WatchKind,
        poll_json, poll_watch,
    };
    use crate::branches::mcp::{ScopeBinding, ScopeRequirement};

    const CONTRACT_VERSION: u64 = 1;

    pub const TOOL_POLL: &str = "mneme_watch_poll";

    const POLL_FIELDS: &[&str] = &[
        "contract_version",
        "request_id",
        "scope",
        "kind",
        "since_revision",
        "entity_id",
        "max_rows",
        "max_fuel",
        "max_delta_tuples",
    ];

    /// Whether `name` is the prospective memory watch MCP tool.
    pub fn is_tool(name: &str) -> bool {
        name == TOOL_POLL
    }

    /// Parsed, validated `mneme_watch_poll` call ready for read-only execution.
    #[derive(Clone, Debug)]
    pub struct ParsedWatchCall {
        pub request_id: String,
        pub request: PollRequest,
    }

    /// Encoded response from one `mneme_watch_poll` MCP call.
    #[derive(Clone, Debug)]
    pub struct WatchReply {
        pub text: String,
        pub ok: bool,
    }

    /// Validate and parse one `mneme_watch_poll` call before opening storage.
    pub fn parse_call(
        name: &str,
        arguments: Option<&serde_json::Value>,
        binding: ScopeBinding<'_>,
    ) -> Result<ParsedWatchCall, mneme_api::ApiError> {
        if name != TOOL_POLL {
            return Err(mneme_api::ApiError::invalid(format!(
                "unknown watch MCP tool {name:?}"
            )));
        }
        let object = arguments
            .and_then(serde_json::Value::as_object)
            .ok_or_else(|| {
                mneme_api::ApiError::invalid(format!("{name} arguments must be an object"))
            })?;
        for key in object.keys() {
            if !POLL_FIELDS.contains(&key.as_str()) {
                return Err(mneme_api::ApiError::invalid(format!(
                    "unsupported argument {key:?} for {name}"
                )));
            }
        }
        check_contract_version(object)?;
        let request_id = required_bounded_str(object, "request_id", MAX_KEY_BYTES)?.to_owned();
        let scope = resolve_scope(object, binding)?;
        let kind_str = required_bounded_str(object, "kind", MAX_ENTITY_FILTER_BYTES)?;
        let kind = WatchKind::parse(kind_str).ok_or_else(|| {
            mneme_api::ApiError::invalid(format!(
                "unsupported watch kind {kind_str:?}; expected playbook-invalidation, conflict, or entity-touch"
            ))
        })?;
        let since_revision = match object.get("since_revision") {
            None => None,
            Some(value) => {
                let hex = value.as_str().ok_or_else(|| {
                    mneme_api::ApiError::invalid("since_revision must be a 32-hex revision id")
                })?;
                let rev = mneme_core::WorkspaceRevisionId::from_hex(hex.trim())
                    .map_err(mneme_api::ApiError::invalid)?;
                Some(rev)
            }
        };
        let entity_raw = optional_bounded_str(object, "entity_id", MAX_ENTITY_FILTER_BYTES)?;
        let entity_filter = EntityFilter::parse(entity_raw).map_err(WatchError::into_api_error)?;
        if kind != WatchKind::EntityTouch && entity_filter != EntityFilter::All {
            return Err(mneme_api::ApiError::invalid(
                "entity_id is only supported for kind=entity-touch",
            ));
        }
        let max_rows = optional_bounded_u64(object, "max_rows", DEFAULT_MAX_ROWS, MAX_ROWS_CAP)?;
        let max_fuel = optional_bounded_u64(object, "max_fuel", DEFAULT_MAX_FUEL, MAX_FUEL_CAP)?;
        let max_delta_tuples = optional_bounded_u32(
            object,
            "max_delta_tuples",
            DEFAULT_MAX_DELTA_TUPLES,
            MAX_DELTA_TUPLES_CAP,
        )?;
        Ok(ParsedWatchCall {
            request_id,
            request: PollRequest {
                scope,
                kind,
                since_revision,
                entity_filter,
                max_rows,
                max_fuel,
                max_delta_tuples,
            },
        })
    }

    /// Execute one read-only `mneme_watch_poll` call statelessly via [`poll_watch`].
    pub fn execute_read(
        workspace: &mut mneme_store::Workspace,
        call: &ParsedWatchCall,
    ) -> Result<WatchReply, mneme_api::ApiError> {
        let output = poll_watch(workspace, &call.request).map_err(WatchError::into_api_error)?;
        encode_poll_reply(&call.request_id, &output)
    }

    /// Execute one read-only `mneme_watch_poll` call through a warm [`WatchCache`].
    pub fn execute_read_cached(
        cache: &mut WatchCache,
        workspace: &mut mneme_store::Workspace,
        call: &ParsedWatchCall,
    ) -> Result<WatchReply, mneme_api::ApiError> {
        let output = cache
            .poll(workspace, &call.request)
            .map_err(WatchError::into_api_error)?;
        encode_poll_reply(&call.request_id, &output)
    }

    /// JSON Schema for `mneme_watch_poll` advertised by `tools/list`.
    pub fn tools(scope_required: ScopeRequirement) -> Vec<serde_json::Value> {
        let mut props = serde_json::Map::new();
        props.insert(
            "contract_version".to_owned(),
            serde_json::json!({
                "type": "integer",
                "const": 1,
                "description": "Required typed-tool contract version. Version 1 is supported."
            }),
        );
        props.insert(
            "request_id".to_owned(),
            serde_json::json!({
                "type": "string",
                "minLength": 1,
                "maxLength": MAX_KEY_BYTES
            }),
        );
        props.insert(
            "scope".to_owned(),
            serde_json::json!({
                "type": "string",
                "pattern": "^(user|workspace|project|agent|task|hypothesis):.+$"
            }),
        );
        props.insert(
            "kind".to_owned(),
            serde_json::json!({
                "type": "string",
                "enum": ["playbook-invalidation", "conflict", "entity-touch"],
                "description": "Prospective memory DBSP watch bundle to evaluate."
            }),
        );
        props.insert(
            "since_revision".to_owned(),
            serde_json::json!({
                "type": "string",
                "pattern": "^[0-9a-f]{32}$",
                "description": "Optional baseline workspace revision cursor; defaults to workspace genesis."
            }),
        );
        props.insert(
            "entity_id".to_owned(),
            serde_json::json!({
                "type": "string",
                "minLength": 1,
                "maxLength": MAX_ENTITY_FILTER_BYTES,
                "description": "Optional 32-hex entity RecordId or entity-type symbol (only valid when kind is entity-touch)."
            }),
        );
        props.insert(
            "max_rows".to_owned(),
            serde_json::json!({
                "type": "integer",
                "minimum": 1,
                "maximum": MAX_ROWS_CAP,
                "default": DEFAULT_MAX_ROWS
            }),
        );
        props.insert(
            "max_fuel".to_owned(),
            serde_json::json!({
                "type": "integer",
                "minimum": 1,
                "maximum": MAX_FUEL_CAP,
                "default": DEFAULT_MAX_FUEL
            }),
        );
        props.insert(
            "max_delta_tuples".to_owned(),
            serde_json::json!({
                "type": "integer",
                "minimum": 1,
                "maximum": MAX_DELTA_TUPLES_CAP,
                "default": DEFAULT_MAX_DELTA_TUPLES
            }),
        );
        let mut required = vec!["contract_version", "request_id"];
        if scope_required == ScopeRequirement::Required {
            required.push("scope");
        }
        required.push("kind");
        vec![serde_json::json!({
            "name": TOOL_POLL,
            "description": "Contract version 1: poll bounded, scope-isolated prospective memory DBSP watch deltas from since_revision (or baseline) to workspace head.",
            "inputSchema": {
                "type": "object",
                "properties": serde_json::Value::Object(props),
                "required": required,
                "additionalProperties": false
            }
        })]
    }

    fn encode_poll_reply(
        request_id: &str,
        output: &super::PollOutput,
    ) -> Result<WatchReply, mneme_api::ApiError> {
        let mut body = poll_json(output);
        if let Some(map) = body.as_object_mut() {
            map.insert("requestId".to_owned(), serde_json::json!(request_id));
        }
        let text = serde_json::to_string(&body).map_err(|_| {
            mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Failed,
                "cannot encode watch poll response",
            )
        })?;
        let bytes = u64::try_from(text.len()).map_err(|_| {
            mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                "watch poll response length is out of range",
            )
        })?;
        if bytes > MAX_MCP_RESPONSE_BYTES {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                format!(
                    "watch poll response exceeds maximum bounded size of {MAX_MCP_RESPONSE_BYTES} bytes"
                ),
            ));
        }
        Ok(WatchReply { text, ok: true })
    }

    fn check_contract_version(
        object: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<(), mneme_api::ApiError> {
        let version = object
            .get("contract_version")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| {
                mneme_api::ApiError::invalid("contract_version must be a non-negative integer")
            })?;
        if version != CONTRACT_VERSION {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::UnsupportedVersion,
                format!(
                    "unsupported contract_version {version}; supported version is {CONTRACT_VERSION}"
                ),
            ));
        }
        Ok(())
    }

    fn resolve_scope(
        object: &serde_json::Map<String, serde_json::Value>,
        binding: ScopeBinding<'_>,
    ) -> Result<mneme_core::ScopeId, mneme_api::ApiError> {
        if let Some(raw) = object.get("scope") {
            let text = raw
                .as_str()
                .ok_or_else(|| mneme_api::ApiError::invalid("scope must be a string"))?;
            return parse_scope_label(text);
        }
        match binding {
            ScopeBinding::ExplicitRequired => {
                Err(mneme_api::ApiError::invalid("scope is required"))
            }
            ScopeBinding::Bound(scopes) => {
                let mut iter = scopes.iter();
                match (iter.next(), iter.next()) {
                    (Some(only), None) => Ok(only.clone()),
                    _ => Err(mneme_api::ApiError::invalid(
                        "scope is required when the session binds multiple scopes",
                    )),
                }
            }
        }
    }

    fn parse_scope_label(text: &str) -> Result<mneme_core::ScopeId, mneme_api::ApiError> {
        let (class, local) = text
            .split_once(':')
            .ok_or_else(|| mneme_api::ApiError::invalid("scope must be class:local"))?;
        let class = mneme_core::ScopeClass::parse(class)
            .ok_or_else(|| mneme_api::ApiError::invalid(format!("unknown scope class {class}")))?;
        mneme_core::ScopeId::new(class, local).map_err(mneme_api::ApiError::invalid)
    }

    fn required_bounded_str<'a>(
        object: &'a serde_json::Map<String, serde_json::Value>,
        field: &str,
        max_bytes: u32,
    ) -> Result<&'a str, mneme_api::ApiError> {
        let text = object
            .get(field)
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a string")))?;
        let trimmed = text.trim();
        let max_len = usize::try_from(max_bytes)
            .map_err(|_| mneme_api::ApiError::invalid(format!("{field} limit out of range")))?;
        if trimmed.is_empty() || trimmed.len() > max_len {
            return Err(mneme_api::ApiError::invalid(format!(
                "{field} must be non-empty and at most {max_bytes} bytes"
            )));
        }
        Ok(trimmed)
    }

    fn optional_bounded_str<'a>(
        object: &'a serde_json::Map<String, serde_json::Value>,
        field: &str,
        max_bytes: u32,
    ) -> Result<Option<&'a str>, mneme_api::ApiError> {
        let Some(value) = object.get(field) else {
            return Ok(None);
        };
        let text = value
            .as_str()
            .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a string")))?;
        let trimmed = text.trim();
        let max_len = usize::try_from(max_bytes)
            .map_err(|_| mneme_api::ApiError::invalid(format!("{field} limit out of range")))?;
        if trimmed.is_empty() || trimmed.len() > max_len {
            return Err(mneme_api::ApiError::invalid(format!(
                "{field} must be non-empty and at most {max_bytes} bytes"
            )));
        }
        Ok(Some(trimmed))
    }

    fn optional_bounded_u64(
        object: &serde_json::Map<String, serde_json::Value>,
        field: &str,
        default: u64,
        max: u64,
    ) -> Result<u64, mneme_api::ApiError> {
        let Some(value) = object.get(field) else {
            return Ok(default);
        };
        let raw = value.as_u64().ok_or_else(|| {
            mneme_api::ApiError::invalid(format!("{field} must be a positive integer"))
        })?;
        if raw == 0 || raw > max {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                format!("{field} must be between 1 and {max}"),
            ));
        }
        Ok(raw)
    }

    fn optional_bounded_u32(
        object: &serde_json::Map<String, serde_json::Value>,
        field: &str,
        default: u32,
        max: u32,
    ) -> Result<u32, mneme_api::ApiError> {
        let Some(value) = object.get(field) else {
            return Ok(default);
        };
        let raw = value.as_u64().ok_or_else(|| {
            mneme_api::ApiError::invalid(format!("{field} must be a positive integer"))
        })?;
        let parsed = u32::try_from(raw)
            .map_err(|_| mneme_api::ApiError::invalid(format!("{field} exceeds u32 range")))?;
        if parsed == 0 || parsed > max {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                format!("{field} must be between 1 and {max}"),
            ));
        }
        Ok(parsed)
    }
}

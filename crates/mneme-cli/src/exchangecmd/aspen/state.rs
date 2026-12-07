//! Relay state: per-scope eligibility barriers, the committed manifest of every
//! stored artifact, and the curator's last curated revision per scope.
//!
//! An artifact is served only through its committed record here, and every
//! decision about it (admitting a put, listing it, serving a get) goes through
//! the same eligibility check on that record: a bundle is eligible when its
//! declared scope heads clear every recorded barrier, it is verified once any
//! barrier exists, and the peer is granted all of its scopes; a chunk is
//! eligible only while an eligible bundle of its device names it, digest and
//! all. [`super::store`] persists this document durably and atomically.

pub(super) const STATE_SCHEMA: &str = "mneme.aspen-relay-state.v2";
/// The serialized state may never exceed this; an update that would is refused.
pub(super) const MAX_STATE_BYTES: usize = 32 * 1024 * 1024;
/// Most scope heads one bundle may declare.
pub(super) const MAX_SCOPE_HEADS: usize = 64;
/// Most distinct scopes the relay records barriers or cursors for.
const MAX_TRACKED_SCOPES: usize = 4_096;
/// Most bundles the relay keeps committed manifests for.
const MAX_TRACKED_BUNDLES: usize = 16_384;
/// Most chunks the relay keeps committed records for.
const MAX_TRACKED_CHUNKS: usize = 65_536;

/// One `(scope, eligibility_generation, head_digest)` coordination point.
///
/// As a barrier it is the floor a scope's bundles must meet; as a bundle
/// declaration it is the state the pushing workspace exported from.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ScopeHead {
    pub(crate) scope: String,
    pub(crate) eligibility_generation: u64,
    pub(crate) head_digest: String,
}

impl ScopeHead {
    /// Validate the head and return it with its scope in canonical text form.
    pub(super) fn canonical(&self) -> Result<Self, String> {
        let scope = crate::parse_scope_id(&self.scope).map_err(|error| error.to_string())?;
        if !super::manifest::is_digest_hex(&self.head_digest) {
            return Err(format!(
                "head digest for {scope} must be 64 lowercase hexadecimal digits"
            ));
        }
        Ok(Self {
            scope: scope.to_string(),
            eligibility_generation: self.eligibility_generation,
            head_digest: self.head_digest.clone(),
        })
    }
}

/// Validate and canonicalize the heads one bundle declares.
pub(super) fn canonical_heads(heads: &[ScopeHead]) -> Result<Vec<ScopeHead>, String> {
    if heads.len() > MAX_SCOPE_HEADS {
        return Err(format!(
            "bundle declares {} scope heads, exceeding limit {MAX_SCOPE_HEADS}",
            heads.len()
        ));
    }
    let mut canonical = heads
        .iter()
        .map(ScopeHead::canonical)
        .collect::<Result<Vec<_>, _>>()?;
    canonical.sort_by(|left, right| left.scope.cmp(&right.scope));
    let unique = canonical
        .windows(2)
        .all(|pair| pair.first().map(|head| &head.scope) != pair.get(1).map(|head| &head.scope));
    if !unique {
        return Err("bundle declares one scope more than once".to_owned());
    }
    Ok(canonical)
}

/// Whether a barrier write moved the floor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BarrierChange {
    Advanced,
    Unchanged,
}

/// The committed manifest of one stored bundle.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct StoredBundle {
    pub(super) device: String,
    pub(super) rel_path: String,
    pub(super) sha256: String,
    pub(super) bytes: u64,
    pub(super) scope_heads: Vec<ScopeHead>,
    pub(super) chunks: Vec<super::manifest::ChunkEntry>,
    /// The manifest's signature verified against a trusted device key and the
    /// bundle authenticated against exactly its declared scopes.
    pub(super) verified: bool,
}

/// The committed record of one stored chunk.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct StoredChunk {
    pub(super) device: String,
    pub(super) rel_path: String,
    pub(super) sha256: String,
    pub(super) bytes: u64,
}

/// A committed artifact of either kind.
pub(super) enum Stored<'a> {
    Bundle(&'a StoredBundle),
    Chunk(&'a StoredChunk),
}

impl Stored<'_> {
    pub(super) fn sha256(&self) -> &str {
        match self {
            Self::Bundle(bundle) => &bundle.sha256,
            Self::Chunk(chunk) => &chunk.sha256,
        }
    }

    pub(super) fn bytes(&self) -> u64 {
        match self {
            Self::Bundle(bundle) => bundle.bytes,
            Self::Chunk(chunk) => chunk.bytes,
        }
    }
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct RelayState {
    schema: String,
    barriers: std::collections::BTreeMap<String, ScopeHead>,
    bundles: std::collections::BTreeMap<String, StoredBundle>,
    chunks: std::collections::BTreeMap<String, StoredChunk>,
    curated: std::collections::BTreeMap<String, String>,
}

impl Default for RelayState {
    fn default() -> Self {
        Self {
            schema: STATE_SCHEMA.to_owned(),
            barriers: std::collections::BTreeMap::new(),
            bundles: std::collections::BTreeMap::new(),
            chunks: std::collections::BTreeMap::new(),
            curated: std::collections::BTreeMap::new(),
        }
    }
}

/// The key one artifact is committed under.
pub(super) fn artifact_key(device: &str, rel_path: &str) -> String {
    format!("{device}/{rel_path}")
}

impl RelayState {
    pub(super) fn decode(bytes: &[u8]) -> Result<Self, String> {
        let state = serde_json::from_slice::<Self>(bytes)
            .map_err(|error| format!("relay state is malformed: {error}"))?;
        if state.schema != STATE_SCHEMA {
            return Err(format!(
                "relay state has schema {:?}, expected {STATE_SCHEMA}",
                state.schema
            ));
        }
        Ok(state)
    }

    /// Encode, refusing a document the relay could not read back.
    pub(super) fn encode(&self, limit: usize) -> Result<Vec<u8>, String> {
        let encoded = serde_json::to_vec_pretty(self)
            .map_err(|error| format!("encode relay state: {error}"))?;
        if encoded.len() > limit {
            return Err(format!(
                "relay state would grow to {} bytes, above its {limit} byte limit; the update is refused",
                encoded.len()
            ));
        }
        Ok(encoded)
    }

    pub(super) fn barrier(&self, scope: &str) -> Option<&ScopeHead> {
        self.barriers.get(scope)
    }

    /// Record `head` as its scope's barrier, only ever moving the floor up.
    ///
    /// A lower generation is a regression and a different head digest at the
    /// recorded generation is a conflicting barrier; both are refused. The same
    /// barrier again is accepted without change.
    pub(super) fn advance_barrier(&mut self, head: ScopeHead) -> Result<BarrierChange, String> {
        if let Some(current) = self.barriers.get(&head.scope) {
            if head.eligibility_generation < current.eligibility_generation {
                return Err(format!(
                    "barrier regression for {}: generation {} is below recorded generation {}",
                    head.scope, head.eligibility_generation, current.eligibility_generation
                ));
            }
            if head.eligibility_generation == current.eligibility_generation {
                if head.head_digest != current.head_digest {
                    return Err(format!(
                        "conflicting barrier for {} at generation {}: head digest differs from the recorded barrier",
                        head.scope, head.eligibility_generation
                    ));
                }
                return Ok(BarrierChange::Unchanged);
            }
        } else if self.barriers.len() >= MAX_TRACKED_SCOPES {
            return Err(format!(
                "relay already tracks {MAX_TRACKED_SCOPES} scope barriers"
            ));
        }
        self.barriers.insert(head.scope.clone(), head);
        Ok(BarrierChange::Advanced)
    }

    /// Whether a bundle declaring `heads` (verified or not) clears every barrier.
    ///
    /// With no barrier recorded every declared bundle is admitted. Once any
    /// barrier exists, a bundle must be verified (its heads signed by a trusted
    /// device key and its content covered by them), and each declared head
    /// must reach its scope's barrier generation.
    pub(super) fn admits(&self, heads: &[ScopeHead], verified: bool) -> Result<(), String> {
        if heads.is_empty() {
            return Err("bundle declares no scope heads".to_owned());
        }
        if self.barriers.is_empty() {
            return Ok(());
        }
        if !verified {
            return Err(
                "unverifiable bundle refused behind recorded scope barriers: no trusted key verified its manifest"
                    .to_owned(),
            );
        }
        for head in heads {
            let Some(barrier) = self.barriers.get(&head.scope) else {
                continue;
            };
            if head.eligibility_generation < barrier.eligibility_generation {
                return Err(format!(
                    "stale bundle for {}: eligibility generation {} is below the scope barrier {}",
                    head.scope, head.eligibility_generation, barrier.eligibility_generation
                ));
            }
        }
        Ok(())
    }

    /// The one eligibility decision behind put, list and get of a bundle.
    pub(super) fn bundle_eligible(
        &self,
        bundle: &StoredBundle,
        access: &super::access::Access,
    ) -> Result<(), String> {
        if !access.permits_all(bundle.scope_heads.iter().map(|head| head.scope.as_str())) {
            return Err("bundle scopes are not all granted to this peer".to_owned());
        }
        self.admits(&bundle.scope_heads, bundle.verified)
    }

    /// The one eligibility decision behind put, list and get of a chunk: an
    /// eligible bundle of the same device names it with the same digest.
    pub(super) fn chunk_eligible(
        &self,
        chunk: &StoredChunk,
        access: &super::access::Access,
    ) -> Result<(), String> {
        let named = self
            .device_bundles(&chunk.device)
            .filter(|bundle| self.bundle_eligible(bundle, access).is_ok())
            .any(|bundle| {
                bundle.chunks.iter().any(|entry| {
                    entry.rel_path == chunk.rel_path
                        && entry.sha256 == chunk.sha256
                        && entry.bytes == chunk.bytes
                })
            });
        if !named {
            return Err(format!(
                "chunk {}/{} is not named by an eligible bundle manifest",
                chunk.device, chunk.rel_path
            ));
        }
        Ok(())
    }

    fn device_bundles<'a>(&'a self, device: &str) -> impl Iterator<Item = &'a StoredBundle> + 'a {
        let prefix = format!("{device}/");
        self.bundles
            .range(prefix.clone()..)
            .take_while(move |(key, _)| key.starts_with(&prefix))
            .map(|(_, bundle)| bundle)
    }

    /// The committed artifact under `key`.
    pub(super) fn artifact(&self, key: &str) -> Option<Stored<'_>> {
        self.bundles
            .get(key)
            .map(Stored::Bundle)
            .or_else(|| self.chunks.get(key).map(Stored::Chunk))
    }

    /// Eligibility of any committed artifact.
    pub(super) fn eligible(
        &self,
        artifact: &Stored<'_>,
        access: &super::access::Access,
    ) -> Result<(), String> {
        match artifact {
            Stored::Bundle(bundle) => self.bundle_eligible(bundle, access),
            Stored::Chunk(chunk) => self.chunk_eligible(chunk, access),
        }
    }

    /// Every committed artifact in key order, bundles and chunks merged.
    ///
    /// Returns the eligible artifacts and how many in the peer's granted
    /// scopes were withheld; artifacts of other scopes are neither listed nor
    /// counted. This applies exactly [`Self::bundle_eligible`] and
    /// [`Self::chunk_eligible`], in one pass over the bundles.
    pub(super) fn eligible_artifacts(
        &self,
        access: &super::access::Access,
    ) -> (Vec<(&str, Stored<'_>)>, usize) {
        let mut eligible = Vec::new();
        let mut withheld = 0_usize;
        let mut named = std::collections::BTreeMap::new();
        for (key, bundle) in &self.bundles {
            if !access.permits_all(bundle.scope_heads.iter().map(|head| head.scope.as_str())) {
                continue;
            }
            let is_eligible = self.admits(&bundle.scope_heads, bundle.verified).is_ok();
            for entry in &bundle.chunks {
                let name = (
                    artifact_key(&bundle.device, &entry.rel_path),
                    entry.sha256.as_str(),
                    entry.bytes,
                );
                let slot = named.entry(name).or_insert(false);
                *slot = *slot || is_eligible;
            }
            if is_eligible {
                eligible.push((key.as_str(), Stored::Bundle(bundle)));
            } else {
                withheld = withheld.saturating_add(1);
            }
        }
        for (key, chunk) in &self.chunks {
            match named.get(&(key.clone(), chunk.sha256.as_str(), chunk.bytes)) {
                Some(true) => eligible.push((key.as_str(), Stored::Chunk(chunk))),
                Some(false) => withheld = withheld.saturating_add(1),
                None => {}
            }
        }
        eligible.sort_by(|left, right| left.0.cmp(right.0));
        (eligible, withheld)
    }

    /// Commit a bundle's manifest; the same bytes again are idempotent.
    pub(super) fn record_bundle(&mut self, bundle: StoredBundle) -> Result<(), String> {
        let key = artifact_key(&bundle.device, &bundle.rel_path);
        if let Some(existing) = self.bundles.get(&key) {
            if existing.sha256 != bundle.sha256 {
                return Err(format!("{key} is already committed with other bytes"));
            }
        } else if self.bundles.len() >= MAX_TRACKED_BUNDLES {
            return Err(format!(
                "relay already tracks {MAX_TRACKED_BUNDLES} bundles"
            ));
        }
        self.bundles.insert(key, bundle);
        Ok(())
    }

    /// Commit a chunk; a different digest under the same name is refused.
    pub(super) fn record_chunk(&mut self, chunk: StoredChunk) -> Result<(), String> {
        let key = artifact_key(&chunk.device, &chunk.rel_path);
        if let Some(existing) = self.chunks.get(&key) {
            if existing.sha256 != chunk.sha256 {
                return Err(format!("{key} is already committed with other bytes"));
            }
        } else if self.chunks.len() >= MAX_TRACKED_CHUNKS {
            return Err(format!("relay already tracks {MAX_TRACKED_CHUNKS} chunks"));
        }
        self.chunks.insert(key, chunk);
        Ok(())
    }

    pub(super) fn curated(&self, scope: &str) -> Option<&str> {
        self.curated.get(scope).map(String::as_str)
    }

    pub(super) fn set_curated(&mut self, scope: String, revision: String) -> Result<(), String> {
        if !self.curated.contains_key(&scope) && self.curated.len() >= MAX_TRACKED_SCOPES {
            return Err(format!(
                "relay already tracks {MAX_TRACKED_SCOPES} curated scopes"
            ));
        }
        self.curated.insert(scope, revision);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(generation: u64, digest: char) -> ScopeHead {
        ScopeHead {
            scope: "user:shared".to_owned(),
            eligibility_generation: generation,
            head_digest: std::iter::repeat_n(digest, 64).collect(),
        }
    }

    fn bundle(verified: bool, generation: u64) -> StoredBundle {
        StoredBundle {
            device: "node-a".to_owned(),
            rel_path: format!("{}.json", "1".repeat(64)),
            sha256: "2".repeat(64),
            bytes: 10,
            scope_heads: vec![head(generation, 'a')],
            chunks: vec![super::super::manifest::ChunkEntry {
                rel_path: format!("assets/{}/0.chunk", "3".repeat(64)),
                sha256: "4".repeat(64),
                bytes: 5,
            }],
            verified,
        }
    }

    #[test]
    fn barriers_only_advance_and_refuse_conflicts() {
        let mut state = RelayState::default();
        assert_eq!(
            state.advance_barrier(head(3, 'a')),
            Ok(BarrierChange::Advanced)
        );
        assert_eq!(
            state.advance_barrier(head(3, 'a')),
            Ok(BarrierChange::Unchanged)
        );
        assert!(state.advance_barrier(head(2, 'a')).is_err());
        assert!(state.advance_barrier(head(3, 'b')).is_err());
        assert_eq!(
            state.advance_barrier(head(4, 'b')),
            Ok(BarrierChange::Advanced)
        );
        assert_eq!(
            state
                .barrier("user:shared")
                .map(|barrier| barrier.eligibility_generation),
            Some(4)
        );
    }

    #[test]
    fn a_recorded_barrier_refuses_stale_undeclared_and_unverified_bundles() {
        let mut state = RelayState::default();
        assert!(state.admits(&[], true).is_err());
        assert_eq!(state.admits(&[head(1, 'c')], false), Ok(()));
        assert_eq!(
            state.advance_barrier(head(3, 'a')),
            Ok(BarrierChange::Advanced)
        );
        assert!(state.admits(&[head(2, 'c')], true).is_err());
        assert!(state.admits(&[head(3, 'c')], false).is_err());
        assert_eq!(state.admits(&[head(3, 'c')], true), Ok(()));
        let mut other = head(1, 'c');
        other.scope = "user:other".to_owned();
        assert_eq!(state.admits(&[other], true), Ok(()));
    }

    #[test]
    fn chunks_follow_their_bundles_eligibility_and_scope() -> Result<(), String> {
        let mut state = RelayState::default();
        let stored = bundle(true, 1);
        let chunk = StoredChunk {
            device: "node-a".to_owned(),
            rel_path: stored
                .chunks
                .first()
                .map(|entry| entry.rel_path.clone())
                .unwrap_or_default(),
            sha256: "4".repeat(64),
            bytes: 5,
        };
        let shared = super::super::access::Access::Scoped(
            std::iter::once("user:shared".to_owned()).collect(),
        );
        let other = super::super::access::Access::Scoped(
            std::iter::once("user:other".to_owned()).collect(),
        );
        assert!(state.chunk_eligible(&chunk, &shared).is_err());
        state.record_bundle(stored)?;
        state.chunk_eligible(&chunk, &shared)?;
        assert!(state.chunk_eligible(&chunk, &other).is_err());
        let mut forged = chunk.clone();
        forged.sha256 = "5".repeat(64);
        assert!(state.chunk_eligible(&forged, &shared).is_err());
        state.advance_barrier(head(2, 'a'))?;
        assert!(state.chunk_eligible(&chunk, &shared).is_err());
        Ok(())
    }

    #[test]
    fn an_oversized_state_is_refused_before_it_is_written() -> Result<(), String> {
        let mut state = RelayState::default();
        state.set_curated("user:shared".to_owned(), "0".repeat(32))?;
        let encoded = state.encode(MAX_STATE_BYTES)?;
        assert_eq!(
            RelayState::decode(&encoded)?
                .curated("user:shared")
                .map(str::len),
            Some(32)
        );
        assert!(state.encode(encoded.len().saturating_sub(1)).is_err());
        Ok(())
    }

    #[test]
    fn heads_are_canonical_and_unique() {
        assert!(canonical_heads(&[head(1, 'a'), head(2, 'b')]).is_err());
        assert!(canonical_heads(&[head(1, 'G')]).is_err());
        let mut bad_scope = head(1, 'a');
        bad_scope.scope = "nonsense".to_owned();
        assert!(canonical_heads(&[bad_scope]).is_err());
        assert_eq!(
            canonical_heads(&[head(1, 'a')]).map(|heads| heads.len()),
            Ok(1)
        );
    }
}

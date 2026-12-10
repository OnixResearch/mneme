//! Relay state: per-scope eligibility barriers, the committed manifest of every
//! stored artifact, and the curator's last curated revision per scope.
//!
//! An artifact is served only through its committed record here, and every
//! decision about it (admitting a put, listing it, serving a get) goes through
//! the same eligibility check on that record, against the relay's *current*
//! trusted keys:
//!
//! - the peer must be granted every scope the bundle declares;
//! - a bundle counts as verified only while the key that verified its signed
//!   manifest is still the device's trusted key, so removing or rotating a key
//!   withdraws everything it admitted — for every peer, including explicit
//!   legacy exchange: a bundle verified under a key the relay no longer
//!   trusts is *revoked*, never demoted to "unverified", and re-putting the
//!   same bytes without a currently trusted key keeps it revoked. Revocation
//!   follows the bytes, not the entry: any unverified record whose digest a
//!   revoked record also names is revoked too, whatever device or name it
//!   was put under;
//! - scoped (granted) access serves only verified bundles; unverified bundles
//!   (never verified by any key) exist only for explicit legacy exchange, and
//!   only before any barrier;
//! - for each declared scope with a barrier, the bundle's head must be the
//!   barrier head or verifiably descend from it. When the barrier carries a
//!   lineage ([`TreeHead`]), the bundle must carry a lineage too, even for the exact
//!   barrier head: either the same history tree, or one a stored
//!   [`Ancestry`] proves extends the barrier's. Only a barrier without a
//!   lineage admits its exact head on generation and digest alone. A higher
//!   generation number alone proves nothing: without the proof the bundle is
//!   withheld.
//!
//! Head commitment verification: `mneme-memory` `SignedBundle` carries a signed
//! `WorkspaceHeadCommitment` (`workspace_revision`, `sequence`,
//! `manifest_digest`, `history_tree_root`, `eligibility_generation`). Before
//! committing a verified bundle, the relay verifies the bundle's own head
//! commitment against the manifest's declared scope heads and history lineage
//! via `verify_bundle_head_with_proof` (or `verify_bundle_head_binding` when
//! lineage is absent), refusing any bundle whose signed head disagrees with
//! the manifest or lacks a commitment.
//!
//! A chunk is eligible only while an eligible bundle of its device names it,
//! digest and all. A barrier only ever moves to a verifiable descendant of
//! itself. [`super::store`] persists this document durably and atomically.
//!
//! [`TreeHead`]: super::lineage::TreeHead
//! [`Ancestry`]: super::lineage::Ancestry

pub(super) const STATE_SCHEMA: &str = "mneme.aspen-relay-state.v3";
/// The serialized state may never exceed this; an update that would is refused.
pub(super) const MAX_STATE_BYTES: usize = 32 * 1024 * 1024;
/// Most scope heads one bundle may declare, and most ancestry proofs it keeps.
pub(super) const MAX_SCOPE_HEADS: usize = 64;
/// Most distinct scopes the relay records barriers or cursors for.
const MAX_TRACKED_SCOPES: usize = 4_096;
/// Most bundles the relay keeps committed manifests for.
pub(super) const MAX_TRACKED_BUNDLES: usize = 16_384;
/// Most chunks the relay keeps committed records for.
pub(super) const MAX_TRACKED_CHUNKS: usize = 65_536;

/// One `(scope, eligibility_generation, head_digest)` coordination point: the
/// state a pushing workspace exported from.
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
    if !scopes_are_unique(&canonical) {
        return Err("bundle declares one scope more than once".to_owned());
    }
    Ok(canonical)
}

/// Whether no two heads declare the same scope (already sorted by scope).
fn scopes_are_unique(heads: &[ScopeHead]) -> bool {
    heads
        .windows(2)
        .all(|pair| pair.first().map(|head| &head.scope) != pair.get(1).map(|head| &head.scope))
}

/// A scope's recorded barrier: the head every served bundle must be, or
/// verifiably descend from.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Barrier {
    pub(crate) scope: String,
    pub(crate) eligibility_generation: u64,
    pub(crate) head_digest: String,
    /// The barrier head's place in its workspace history. Without it only the
    /// exact barrier head is eligible, and the barrier cannot advance.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) lineage: Option<super::lineage::TreeHead>,
}

/// A barrier write: the new head, its lineage, and the proof that it descends
/// from the recorded barrier.
pub(super) struct BarrierWrite {
    pub(super) head: ScopeHead,
    pub(super) lineage: Option<super::lineage::TreeHead>,
    pub(super) ancestry: Option<super::lineage::Ancestry>,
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
    /// The signed lineage of the declared heads (checked against them).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) lineage: Option<super::lineage::TreeHead>,
    /// Ancestry proofs from barrier lineages to [`Self::lineage`], one per
    /// distinct barrier tree size, as presented with the push.
    #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
    pub(super) ancestry: Vec<super::lineage::Ancestry>,
    /// The device key (64 hex digits) that verified the signed manifest and
    /// authenticated the bundle against exactly its declared scopes; `None`
    /// when no trusted key did. It counts only while it is still trusted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) verified_key: Option<String>,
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
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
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

/// Who is asking, and which device keys the relay trusts right now.
pub(super) struct Viewer<'a> {
    pub(super) access: &'a super::access::Admission,
    /// Device → trusted exchange public key (64 hex digits).
    pub(super) trusted: &'a std::collections::BTreeMap<String, String>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Ledger {
    schema: String,
    barriers: std::collections::BTreeMap<String, Barrier>,
    bundles: std::collections::BTreeMap<String, StoredBundle>,
    chunks: std::collections::BTreeMap<String, StoredChunk>,
    curated: std::collections::BTreeMap<String, String>,
}

impl Default for Ledger {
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

/// The `(device, relPath)` name one artifact is committed under; named
/// fields keep the two from being swapped.
#[derive(Clone, Copy)]
pub(super) struct ArtifactName<'a> {
    pub(super) device: &'a str,
    pub(super) rel_path: &'a str,
}

impl ArtifactName<'_> {
    /// The state key: `device/relPath`.
    pub(super) fn key(self) -> String {
        format!("{}/{}", self.device, self.rel_path)
    }
}

impl Ledger {
    pub(super) fn decode(bytes: &[u8]) -> Result<Self, String> {
        let schema = serde_json::from_slice::<SchemaProbe>(bytes)
            .map_err(|error| format!("relay state is malformed: {error}"))?
            .schema;
        if schema != STATE_SCHEMA {
            return Err(format!(
                "relay state has schema {schema:?}, expected {STATE_SCHEMA}; initialize a new store and re-push from every device"
            ));
        }
        serde_json::from_slice::<Self>(bytes)
            .map_err(|error| format!("relay state is malformed: {error}"))
    }

    /// Encode, refusing a document the relay could not read back.
    pub(super) fn encode(&self, max_bytes: usize) -> Result<Vec<u8>, String> {
        let encoded = serde_json::to_vec_pretty(self)
            .map_err(|error| format!("encode relay state: {error}"))?;
        if encoded.len() > max_bytes {
            return Err(format!(
                "relay state would grow to {} bytes, above its {max_bytes} byte limit; the update is refused",
                encoded.len()
            ));
        }
        Ok(encoded)
    }

    pub(super) fn barrier(&self, scope: &str) -> Option<&Barrier> {
        self.barriers.get(scope)
    }

    /// Every object digest a committed record names.
    pub(super) fn referenced_objects(&self) -> std::collections::BTreeSet<&str> {
        self.bundles
            .values()
            .map(|bundle| bundle.sha256.as_str())
            .chain(self.chunks.values().map(|chunk| chunk.sha256.as_str()))
            .collect()
    }

    /// Record a barrier, only ever moving it to a verifiable descendant.
    ///
    /// A lower generation is a regression. Any other head is accepted only
    /// when both barriers carry lineages and the write proves the recorded
    /// one is a prefix of the new one (commits without retention keep the
    /// generation, so a descendant may share it); anything else is refused
    /// as a conflicting head. The same head again is accepted unchanged only
    /// with the same lineage (or none on both sides): a barrier's lineage is
    /// fixed when it is recorded, so a replay that adds, drops or changes it
    /// is refused rather than reported as if it had been stored.
    pub(super) fn advance_barrier(&mut self, write: BarrierWrite) -> Result<BarrierChange, String> {
        let BarrierWrite {
            head,
            lineage,
            ancestry,
        } = write;
        if let Some(lineage) = &lineage {
            lineage.binds(head.eligibility_generation, &head.head_digest)?;
        }
        if let Some(current) = self.barriers.get(&head.scope) {
            let is_recorded_lineage = current.lineage == lineage;
            if let Some(change) = replay_of(current, &head, lineage.as_ref(), is_recorded_lineage)?
            {
                return Ok(change);
            }
            refuse_conflict(current, &head, lineage.as_ref(), ancestry.as_ref())?;
        } else if self.barriers.len() >= MAX_TRACKED_SCOPES {
            return Err(format!(
                "relay already tracks {MAX_TRACKED_SCOPES} scope barriers"
            ));
        }
        let scope = head.scope.clone();
        self.record_barrier(head, lineage);
        debug_assert!(self.barriers.contains_key(&scope));
        debug_assert!(self.barriers.len() <= MAX_TRACKED_SCOPES);
        Ok(BarrierChange::Advanced)
    }

    /// Commit `head`, carrying `lineage`, as its scope's recorded barrier.
    fn record_barrier(&mut self, head: ScopeHead, lineage: Option<super::lineage::TreeHead>) {
        self.barriers.insert(
            head.scope.clone(),
            Barrier {
                scope: head.scope,
                eligibility_generation: head.eligibility_generation,
                head_digest: head.head_digest,
                lineage,
            },
        );
    }

    /// Whether `bundle` counts as verified under the currently trusted keys.
    ///
    /// `revoked` holds every digest some committed record was verified under
    /// a key the relay no longer trusts (see [`Self::revoked_digests`]); an
    /// unverified record of those bytes, under any device or name, is revoked
    /// with them.
    fn verification(
        bundle: &StoredBundle,
        trusted: &std::collections::BTreeMap<String, String>,
        revoked: &std::collections::BTreeSet<&str>,
    ) -> Verification {
        match &bundle.verified_key {
            None if revoked.contains(bundle.sha256.as_str()) => Verification::Revoked,
            None => Verification::Never,
            Some(key) if trusted.get(&bundle.device) == Some(key) => Verification::Current,
            Some(_) => Verification::Revoked,
        }
    }

    /// The digest of every committed bundle verified under a key the relay no
    /// longer trusts for its device: the bytes whose withdrawal no other
    /// device entry may undo.
    fn revoked_digests(
        &self,
        trusted: &std::collections::BTreeMap<String, String>,
    ) -> std::collections::BTreeSet<&str> {
        self.bundles
            .values()
            .filter(|bundle| {
                bundle
                    .verified_key
                    .as_ref()
                    .is_some_and(|key| trusted.get(&bundle.device) != Some(key))
            })
            .map(|bundle| bundle.sha256.as_str())
            .collect()
    }

    /// Keep a revocation sticky: a re-put of committed bytes that no
    /// currently trusted key verifies inherits the committed record's
    /// verifying key, so bytes once verified under a since-removed or rotated
    /// key stay revoked rather than becoming merely "unverified". The same
    /// bytes under another entry are revoked through [`Self::revoked_digests`].
    pub(super) fn carry_verification(&self, bundle: &mut StoredBundle) {
        if bundle.verified_key.is_some() {
            return;
        }
        let key = ArtifactName {
            device: &bundle.device,
            rel_path: &bundle.rel_path,
        }
        .key();
        if let Some(existing) = self.bundles.get(&key)
            && existing.sha256 == bundle.sha256
        {
            bundle.verified_key.clone_from(&existing.verified_key);
        }
    }

    /// Whether `bundle` may be served to or admitted from `viewer`, apart from
    /// its scopes being granted (see [`Self::bundle_eligible`]).
    #[cfg(test)]
    fn admits(&self, bundle: &StoredBundle, viewer: &Viewer<'_>) -> Result<(), String> {
        self.admits_with(bundle, viewer, &self.revoked_digests(viewer.trusted))
    }

    /// [`Self::admits`] against an already computed revoked-digest set.
    fn admits_with(
        &self,
        bundle: &StoredBundle,
        viewer: &Viewer<'_>,
        revoked: &std::collections::BTreeSet<&str>,
    ) -> Result<(), String> {
        if bundle.scope_heads.is_empty() {
            return Err("bundle declares no scope heads".to_owned());
        }
        self.admit_verification(bundle, viewer, revoked)?;
        for head in &bundle.scope_heads {
            if let Some(barrier) = self.barriers.get(&head.scope) {
                clears(barrier, head, bundle)?;
            }
        }
        Ok(())
    }

    /// The verification half of [`Self::admits_with`]: a bundle is served only
    /// while a currently trusted key verifies it, except for explicit legacy
    /// exchange of never-verified bytes before any barrier.
    fn admit_verification(
        &self,
        bundle: &StoredBundle,
        viewer: &Viewer<'_>,
        revoked: &std::collections::BTreeSet<&str>,
    ) -> Result<(), String> {
        match Self::verification(bundle, viewer.trusted, revoked) {
            Verification::Current => Ok(()),
            Verification::Revoked => Err(revoked_refusal(bundle)),
            Verification::Never => match viewer.access {
                super::access::Admission::Scoped(_) => Err(unverified_refusal(bundle)),
                super::access::Admission::Legacy => self.admit_legacy(),
            },
        }
    }

    /// Legacy exchange admits never-verified bundles only before any barrier.
    fn admit_legacy(&self) -> Result<(), String> {
        if self.barriers.is_empty() {
            return Ok(());
        }
        Err(
            "unverifiable bundle refused behind recorded scope barriers: no trusted key verified its manifest"
                .to_owned(),
        )
    }

    /// The one eligibility decision behind put, list and get of a bundle.
    pub(super) fn bundle_eligible(
        &self,
        bundle: &StoredBundle,
        viewer: &Viewer<'_>,
    ) -> Result<(), String> {
        self.bundle_eligible_with(bundle, viewer, &self.revoked_digests(viewer.trusted))
    }

    /// [`Self::bundle_eligible`] against an already computed revoked-digest set.
    fn bundle_eligible_with(
        &self,
        bundle: &StoredBundle,
        viewer: &Viewer<'_>,
        revoked: &std::collections::BTreeSet<&str>,
    ) -> Result<(), String> {
        if !permits_scopes(bundle, viewer) {
            return Err("bundle scopes are not all granted to this peer".to_owned());
        }
        self.admits_with(bundle, viewer, revoked)
    }

    /// The one eligibility decision behind put, list and get of a chunk: an
    /// eligible bundle of the same device names it with the same digest.
    pub(super) fn chunk_eligible(
        &self,
        chunk: &StoredChunk,
        viewer: &Viewer<'_>,
    ) -> Result<(), String> {
        let revoked = self.revoked_digests(viewer.trusted);
        let is_named = self.names_chunk(chunk, viewer, &revoked);
        if !is_named {
            return Err(format!(
                "chunk {}/{} is not named by an eligible bundle manifest",
                chunk.device, chunk.rel_path
            ));
        }
        Ok(())
    }

    /// Whether an eligible bundle of the chunk's device names it, digest and all.
    fn names_chunk(
        &self,
        chunk: &StoredChunk,
        viewer: &Viewer<'_>,
        revoked: &std::collections::BTreeSet<&str>,
    ) -> bool {
        self.device_bundles(&chunk.device)
            .filter(|bundle| self.bundle_eligible_with(bundle, viewer, revoked).is_ok())
            .any(|bundle| {
                bundle.chunks.iter().any(|entry| {
                    entry.rel_path == chunk.rel_path
                        && entry.sha256 == chunk.sha256
                        && entry.bytes == chunk.bytes
                })
            })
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
        viewer: &Viewer<'_>,
    ) -> Result<(), String> {
        match artifact {
            Stored::Bundle(bundle) => self.bundle_eligible(bundle, viewer),
            Stored::Chunk(chunk) => self.chunk_eligible(chunk, viewer),
        }
    }

    /// Every committed artifact in key order, bundles and chunks merged.
    ///
    /// Returns the eligible artifacts and how many in the peer's granted
    /// scopes were withheld; artifacts of other scopes are neither listed nor
    /// counted. This applies exactly [`Self::bundle_eligible`] and
    /// [`Self::chunk_eligible`], in one pass over the bundles.
    pub(super) fn eligible_artifacts(&self, viewer: &Viewer<'_>) -> (Vec<(&str, Stored<'_>)>, u64) {
        let mut eligible = Vec::with_capacity(self.bundles.len().saturating_add(self.chunks.len()));
        let mut withheld = 0_u64;
        let mut named = std::collections::BTreeMap::new();
        let revoked = self.revoked_digests(viewer.trusted);
        for (key, bundle) in &self.bundles {
            if !permits_scopes(bundle, viewer) {
                continue;
            }
            let is_eligible = self.admits_with(bundle, viewer, &revoked).is_ok();
            note_chunks(bundle, is_eligible, &mut named);
            if is_eligible {
                eligible.push((key.as_str(), Stored::Bundle(bundle)));
            } else {
                withheld = withheld.saturating_add(1);
            }
        }
        let withheld_chunks = self.chunk_artifacts(&named, &mut eligible);
        eligible.sort_by(|left, right| left.0.cmp(right.0));
        // Bundle and chunk names are disjoint, so keys are unique and sorted.
        debug_assert!(
            eligible
                .windows(2)
                .all(|pair| pair.first().map(|entry| entry.0) < pair.get(1).map(|entry| entry.0))
        );
        debug_assert!(eligible.len() <= self.bundles.len().saturating_add(self.chunks.len()));
        (eligible, withheld.saturating_add(withheld_chunks))
    }

    /// Add every chunk an eligible bundle names; count the withheld ones.
    fn chunk_artifacts<'a>(
        &'a self,
        named: &std::collections::BTreeMap<(String, &'a str, u64), bool>,
        eligible: &mut Vec<(&'a str, Stored<'a>)>,
    ) -> u64 {
        let mut withheld = 0_u64;
        for (key, chunk) in &self.chunks {
            match named.get(&(key.clone(), chunk.sha256.as_str(), chunk.bytes)) {
                Some(true) => eligible.push((key.as_str(), Stored::Chunk(chunk))),
                Some(false) => withheld = withheld.saturating_add(1),
                None => {}
            }
        }
        withheld
    }

    /// Commit a bundle's manifest. The same bytes again replace its lineage,
    /// ancestry proofs and verification with the newer push's.
    pub(super) fn record_bundle(&mut self, bundle: StoredBundle) -> Result<(), String> {
        let key = ArtifactName {
            device: &bundle.device,
            rel_path: &bundle.rel_path,
        }
        .key();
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
        let key = ArtifactName {
            device: &chunk.device,
            rel_path: &chunk.rel_path,
        }
        .key();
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

    pub(super) fn set_curated(
        &mut self,
        scope: mneme_core::ScopeId,
        revision: String,
    ) -> Result<(), String> {
        let scope = scope.to_string();
        if !self.curated.contains_key(&scope) && self.curated.len() >= MAX_TRACKED_SCOPES {
            return Err(format!(
                "relay already tracks {MAX_TRACKED_SCOPES} curated scopes"
            ));
        }
        self.curated.insert(scope, revision);
        Ok(())
    }
}

#[derive(serde::Deserialize)]
struct SchemaProbe {
    schema: String,
}

/// How a committed bundle stands against the currently trusted keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Verification {
    /// Verified by the device's currently trusted key.
    Current,
    /// No trusted key ever verified it.
    Never,
    /// Verified by a key the relay no longer trusts for that device.
    Revoked,
}

/// Whether the peer is granted every scope the bundle declares.
fn permits_scopes(bundle: &StoredBundle, viewer: &Viewer<'_>) -> bool {
    viewer
        .access
        .permits_all(bundle.scope_heads.iter().map(|head| head.scope.as_str()))
}

/// Record, per chunk name of `bundle`, whether any eligible bundle names it.
fn note_chunks<'a>(
    bundle: &'a StoredBundle,
    is_eligible: bool,
    named: &mut std::collections::BTreeMap<(String, &'a str, u64), bool>,
) {
    for entry in &bundle.chunks {
        let name = (
            ArtifactName {
                device: &bundle.device,
                rel_path: &entry.rel_path,
            }
            .key(),
            entry.sha256.as_str(),
            entry.bytes,
        );
        let slot = named.entry(name).or_insert(false);
        *slot = *slot || is_eligible;
    }
}

/// The refusal for a bundle verified by a key the relay no longer trusts.
fn revoked_refusal(bundle: &StoredBundle) -> String {
    format!(
        "bundle {} from {} was verified, under this or another device entry, by a device key the relay no longer trusts (removed or rotated); its bytes stay withdrawn for every peer and every device entry, including legacy exchange, until the device re-pushes them under its current key",
        bundle.sha256, bundle.device
    )
}

/// The refusal for a never-verified bundle under scoped access.
fn unverified_refusal(bundle: &StoredBundle) -> String {
    format!(
        "bundle from {} is not verified by a currently trusted device key; scoped exchange serves only verified bundles",
        bundle.device
    )
}

/// The outcome of writing `head` over `current`, the barrier recorded for its
/// scope: `Some(Unchanged)` for a replay of the recorded head, `None` when the
/// write is an advance that still has to prove its ancestry.
fn replay_of(
    current: &Barrier,
    head: &ScopeHead,
    lineage: Option<&super::lineage::TreeHead>,
    is_recorded_lineage: bool,
) -> Result<Option<BarrierChange>, String> {
    if head.eligibility_generation < current.eligibility_generation {
        return Err(format!(
            "barrier regression for {}: generation {} is below recorded generation {}",
            head.scope, head.eligibility_generation, current.eligibility_generation
        ));
    }
    let is_same_generation = head.eligibility_generation == current.eligibility_generation;
    if !is_same_generation || head.head_digest != current.head_digest {
        return Ok(None);
    }
    if is_recorded_lineage {
        return Ok(Some(BarrierChange::Unchanged));
    }
    Err(same_head_refusal(head, lineage, current))
}

/// The refusal for a replay of the recorded head under another lineage.
fn same_head_refusal(
    head: &ScopeHead,
    lineage: Option<&super::lineage::TreeHead>,
    current: &Barrier,
) -> String {
    format!(
        "conflicting barrier for {} at generation {}: the head is the recorded barrier head but its lineage ({}) differs from the recorded lineage ({}); a barrier's lineage is fixed when it is recorded",
        head.scope,
        head.eligibility_generation,
        describe_lineage(lineage),
        describe_lineage(current.lineage.as_ref()),
    )
}

/// Refuse a head that is not a verifiable descendant of the recorded barrier.
fn refuse_conflict(
    current: &Barrier,
    head: &ScopeHead,
    lineage: Option<&super::lineage::TreeHead>,
    ancestry: Option<&super::lineage::Ancestry>,
) -> Result<(), String> {
    descends(current, lineage, ancestry).map_err(|reason| {
        if head.eligibility_generation == current.eligibility_generation {
            format!(
                "conflicting barrier for {} at generation {}: head digest differs from the recorded barrier and is not a verifiable descendant of it ({reason})",
                head.scope, head.eligibility_generation
            )
        } else {
            format!(
                "conflicting barrier for {}: generation {} is not a verifiable descendant of the recorded barrier at generation {} ({reason})",
                head.scope, head.eligibility_generation, current.eligibility_generation
            )
        }
    })
}

/// Whether a new barrier with `lineage` provably descends from `current`.
fn descends(
    current: &Barrier,
    lineage: Option<&super::lineage::TreeHead>,
    ancestry: Option<&super::lineage::Ancestry>,
) -> Result<(), String> {
    let older = current
        .lineage
        .as_ref()
        .ok_or("the recorded barrier has no lineage to prove ancestry against")?;
    let newer = lineage.ok_or("the new barrier carries no lineage")?;
    let proof = ancestry.ok_or("no ancestry proof was presented")?;
    proof.proves(older, newer)
}

/// A barrier lineage, as named in a refusal.
fn describe_lineage(lineage: Option<&super::lineage::TreeHead>) -> String {
    lineage.map_or_else(
        || "none".to_owned(),
        |lineage| format!("tree size {} root {}", lineage.leaf_count, lineage.root),
    )
}

/// Whether `head` of `bundle` is `barrier`'s head or a verified descendant.
fn clears(barrier: &Barrier, head: &ScopeHead, bundle: &StoredBundle) -> Result<(), String> {
    if head.eligibility_generation < barrier.eligibility_generation {
        return Err(format!(
            "stale bundle for {}: eligibility generation {} is below the scope barrier {}",
            head.scope, head.eligibility_generation, barrier.eligibility_generation
        ));
    }
    let is_exact = head.eligibility_generation == barrier.eligibility_generation
        && head.head_digest == barrier.head_digest;
    match barrier.lineage.as_ref() {
        None if is_exact => Ok(()),
        None => Err(unproven(
            head,
            "the barrier has no lineage, so only its exact head is eligible",
        )),
        Some(older) => clears_lineage(head, bundle, older),
    }
}

/// A barrier with a lineage: whatever the head, the bundle's lineage (bound to
/// its heads when the manifest was validated) must be the barrier's own
/// history tree or proven to extend it.
fn clears_lineage(
    head: &ScopeHead,
    bundle: &StoredBundle,
    older: &super::lineage::TreeHead,
) -> Result<(), String> {
    let newer = bundle.lineage.as_ref().ok_or_else(|| {
        unproven(
            head,
            "the barrier carries a lineage and the bundle carries none to check against it",
        )
    })?;
    if newer.leaf_count == older.leaf_count && newer.root == older.root {
        return Ok(());
    }
    stored_ancestry(head, bundle, older)?
        .proves(older, newer)
        .map_err(|detail| unproven(head, &detail))
}

/// The stored ancestry proof from `older`'s tree size, refused when absent.
fn stored_ancestry<'a>(
    head: &ScopeHead,
    bundle: &'a StoredBundle,
    older: &super::lineage::TreeHead,
) -> Result<&'a super::lineage::Ancestry, String> {
    bundle
        .ancestry
        .iter()
        .find(|proof| proof.old_leaf_count == older.leaf_count)
        .ok_or_else(|| {
            unproven(
                head,
                "ancestry proof unavailable; push again to prove ancestry",
            )
        })
}

/// The refusal for a head neither the barrier head nor a verified descendant.
fn unproven(head: &ScopeHead, reason: &str) -> String {
    format!(
        "bundle head for {} is neither the scope barrier head nor a verifiable descendant of it: {reason}",
        head.scope
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "4444444444444444444444444444444444444444444444444444444444444444";

    fn head(generation: u64, digest: char) -> ScopeHead {
        ScopeHead {
            scope: "user:shared".to_owned(),
            eligibility_generation: generation,
            head_digest: std::iter::repeat_n(digest, 64).collect(),
        }
    }

    fn write(head: ScopeHead) -> BarrierWrite {
        BarrierWrite {
            head,
            lineage: None,
            ancestry: None,
        }
    }

    fn bundle(verified: bool, scope_head: ScopeHead) -> StoredBundle {
        StoredBundle {
            device: "node-a".to_owned(),
            rel_path: format!("{}.json", "1".repeat(64)),
            sha256: "2".repeat(64),
            bytes: 10,
            scope_heads: vec![scope_head],
            chunks: vec![super::super::manifest::ChunkEntry {
                rel_path: format!("assets/{}/0.chunk", "3".repeat(64)),
                sha256: "4".repeat(64),
                bytes: 5,
            }],
            lineage: None,
            ancestry: Vec::new(),
            verified_key: verified.then(|| KEY.to_owned()),
        }
    }

    fn trusted() -> std::collections::BTreeMap<String, String> {
        std::iter::once(("node-a".to_owned(), KEY.to_owned())).collect()
    }

    fn shared() -> super::super::access::Admission {
        super::super::access::Admission::Scoped(std::iter::once("user:shared".to_owned()).collect())
    }

    #[test]
    fn barriers_only_advance_to_verifiable_descendants() {
        let mut state = Ledger::default();
        assert_eq!(
            state.advance_barrier(write(head(3, 'a'))),
            Ok(BarrierChange::Advanced)
        );
        assert_eq!(
            state.advance_barrier(write(head(3, 'a'))),
            Ok(BarrierChange::Unchanged)
        );
        assert!(state.advance_barrier(write(head(2, 'a'))).is_err());
        assert!(state.advance_barrier(write(head(3, 'b'))).is_err());
        // A higher generation with no proof that it descends from the
        // recorded barrier is a conflicting head, not an advance.
        assert!(
            state
                .advance_barrier(write(head(4, 'b')))
                .is_err_and(|detail| detail.contains("not a verifiable descendant"))
        );
        assert_eq!(
            state
                .barrier("user:shared")
                .map(|barrier| barrier.eligibility_generation),
            Some(3)
        );
    }

    #[test]
    fn a_conflicting_head_at_or_above_the_barrier_generation_is_never_eligible() {
        let mut state = Ledger::default();
        let trusted = trusted();
        let access = shared();
        let viewer = Viewer {
            access: &access,
            trusted: &trusted,
        };
        assert_eq!(state.admits(&bundle(true, head(1, 'c')), &viewer), Ok(()));
        assert_eq!(
            state.advance_barrier(write(head(3, 'a'))),
            Ok(BarrierChange::Advanced)
        );
        assert!(
            state
                .admits(&bundle(true, head(2, 'a')), &viewer)
                .is_err_and(|detail| detail.contains("stale bundle"))
        );
        // Generation 3 with digest c is behind barrier generation 3 digest a.
        assert!(
            state
                .admits(&bundle(true, head(3, 'c')), &viewer)
                .is_err_and(|detail| detail.contains("nor a verifiable descendant"))
        );
        // So is any higher generation that cannot prove its ancestry.
        assert!(state.admits(&bundle(true, head(9, 'c')), &viewer).is_err());
        assert_eq!(state.admits(&bundle(true, head(3, 'a')), &viewer), Ok(()));
        assert!(state.admits(&bundle(false, head(3, 'a')), &viewer).is_err());
        let mut other = head(1, 'c');
        other.scope = "user:other".to_owned();
        assert_eq!(state.admits(&bundle(true, other), &viewer), Ok(()));
    }

    #[test]
    fn scoped_access_needs_a_still_trusted_verifying_key() {
        let state = Ledger::default();
        let access = shared();
        let mut trusted = trusted();
        let viewer = Viewer {
            access: &access,
            trusted: &trusted,
        };
        // Before any barrier, an unverified bundle is still not served to a
        // scoped peer.
        assert!(state.admits(&bundle(false, head(1, 'c')), &viewer).is_err());
        assert_eq!(state.admits(&bundle(true, head(1, 'c')), &viewer), Ok(()));
        let legacy = super::super::access::Admission::Legacy;
        let legacy_viewer = Viewer {
            access: &legacy,
            trusted: &trusted,
        };
        assert_eq!(
            state.admits(&bundle(false, head(1, 'c')), &legacy_viewer),
            Ok(())
        );
        // Rotating the device key withdraws what the old key verified.
        trusted.insert("node-a".to_owned(), "5".repeat(64));
        let rotated = Viewer {
            access: &access,
            trusted: &trusted,
        };
        assert!(state.admits(&bundle(true, head(1, 'c')), &rotated).is_err());
        trusted.clear();
        let removed = Viewer {
            access: &access,
            trusted: &trusted,
        };
        assert!(state.admits(&bundle(true, head(1, 'c')), &removed).is_err());
    }

    #[test]
    fn a_bundle_verified_under_a_revoked_key_is_refused_even_for_legacy_exchange()
    -> Result<(), String> {
        let mut state = Ledger::default();
        let legacy = super::super::access::Admission::Legacy;
        let mut trusted = trusted();
        state.record_bundle(bundle(true, head(1, 'c')))?;
        trusted.insert("node-a".to_owned(), "5".repeat(64));
        let rotated = Viewer {
            access: &legacy,
            trusted: &trusted,
        };
        assert!(
            state
                .admits(&bundle(true, head(1, 'c')), &rotated)
                .is_err_and(|detail| detail.contains("no longer trusts"))
        );
        // Never-verified bytes remain the explicit legacy path; the revoked
        // bytes do not, even as a fresh unverified record.
        let mut unrelated = bundle(false, head(1, 'c'));
        unrelated.sha256 = "9".repeat(64);
        assert_eq!(state.admits(&unrelated, &rotated), Ok(()));
        assert!(
            state
                .admits(&bundle(false, head(1, 'c')), &rotated)
                .is_err()
        );
        // Re-putting the same bytes without a trusted key keeps them revoked.
        let mut reput = bundle(false, head(1, 'c'));
        state.carry_verification(&mut reput);
        assert_eq!(reput.verified_key.as_deref(), Some(KEY));
        assert!(state.admits(&reput, &rotated).is_err());
        trusted.clear();
        let removed = Viewer {
            access: &legacy,
            trusted: &trusted,
        };
        assert!(state.admits(&reput, &removed).is_err());
        Ok(())
    }

    fn lineage(leaf_count: u64, root: char) -> super::super::lineage::TreeHead {
        super::super::lineage::TreeHead {
            leaf_count,
            root: std::iter::repeat_n(root, 64).collect(),
            head_revision: "6".repeat(32),
            tip_generation: 1,
            tip_path: Vec::new(),
        }
    }

    #[test]
    fn a_barrier_lineage_is_checked_even_for_its_exact_head() {
        let mut state = Ledger::default();
        let barrier_head = head(3, 'a');
        state.barriers.insert(
            barrier_head.scope.clone(),
            Barrier {
                scope: barrier_head.scope.clone(),
                eligibility_generation: barrier_head.eligibility_generation,
                head_digest: barrier_head.head_digest.clone(),
                lineage: Some(lineage(4, 'b')),
            },
        );
        let trusted = trusted();
        let access = shared();
        let viewer = Viewer {
            access: &access,
            trusted: &trusted,
        };
        // The exact head without a lineage no longer clears a barrier that has one.
        assert!(
            state
                .admits(&bundle(true, head(3, 'a')), &viewer)
                .is_err_and(|detail| detail.contains("carries none"))
        );
        // Nor does the exact head on another history tree.
        let mut diverged = bundle(true, head(3, 'a'));
        diverged.lineage = Some(lineage(4, 'c'));
        assert!(state.admits(&diverged, &viewer).is_err());
        let mut same = bundle(true, head(3, 'a'));
        same.lineage = Some(lineage(4, 'b'));
        assert_eq!(state.admits(&same, &viewer), Ok(()));
    }

    #[test]
    fn a_barrier_replay_is_unchanged_only_with_the_recorded_lineage() {
        let mut state = Ledger::default();
        let barrier_head = head(3, 'a');
        let recorded = Barrier {
            scope: barrier_head.scope.clone(),
            eligibility_generation: barrier_head.eligibility_generation,
            head_digest: barrier_head.head_digest.clone(),
            lineage: Some(lineage(4, 'b')),
        };
        state
            .barriers
            .insert(barrier_head.scope.clone(), recorded.clone());
        // Replaying the head without its lineage is refused, not reported
        // unchanged, and the recorded barrier keeps its lineage.
        assert!(
            state
                .advance_barrier(write(head(3, 'a')))
                .is_err_and(|detail| detail.contains("lineage (none) differs"))
        );
        assert_eq!(state.barrier("user:shared"), Some(&recorded));
        // A lineage-free barrier replayed lineage-free is unchanged.
        let mut bare = Ledger::default();
        assert_eq!(
            bare.advance_barrier(write(head(3, 'a'))),
            Ok(BarrierChange::Advanced)
        );
        assert_eq!(
            bare.advance_barrier(write(head(3, 'a'))),
            Ok(BarrierChange::Unchanged)
        );
        assert_eq!(
            bare.barrier("user:shared")
                .map(|barrier| barrier.lineage.is_none()),
            Some(true)
        );
    }

    #[test]
    fn revocation_follows_the_bytes_into_every_device_entry() -> Result<(), String> {
        let mut state = Ledger::default();
        let legacy = super::super::access::Admission::Legacy;
        let mut trusted = trusted();
        // The same bytes are first put under a keyless device, then verified
        // under node-a's key.
        let mut copy = bundle(false, head(1, 'c'));
        copy.device = "node-b".to_owned();
        state.record_bundle(copy.clone())?;
        state.record_bundle(bundle(true, head(1, 'c')))?;
        let current = Viewer {
            access: &legacy,
            trusted: &trusted,
        };
        // While node-a's key is trusted the keyless copy is merely unverified.
        assert_eq!(state.bundle_eligible(&copy, &current), Ok(()));
        trusted.insert("node-a".to_owned(), "5".repeat(64));
        let rotated = Viewer {
            access: &legacy,
            trusted: &trusted,
        };
        // Rotating node-a's key withdraws the bytes under node-b too, and a
        // fresh keyless put of them under yet another device is refused.
        assert!(
            state
                .bundle_eligible(&copy, &rotated)
                .is_err_and(|detail| detail.contains("no longer trusts"))
        );
        let mut another = bundle(false, head(1, 'c'));
        another.device = "node-c".to_owned();
        assert!(state.bundle_eligible(&another, &rotated).is_err());
        let (listed, withheld) = state.eligible_artifacts(&rotated);
        assert!(listed.is_empty());
        assert_eq!(withheld, 2);
        // Different bytes under a keyless device stay the legacy path.
        let mut unrelated = bundle(false, head(1, 'c'));
        unrelated.device = "node-c".to_owned();
        unrelated.sha256 = "9".repeat(64);
        assert_eq!(state.bundle_eligible(&unrelated, &rotated), Ok(()));
        Ok(())
    }

    #[test]
    fn chunks_follow_their_bundles_eligibility_and_scope() -> Result<(), String> {
        let mut state = Ledger::default();
        let stored = bundle(true, head(1, 'a'));
        let chunk = StoredChunk {
            device: "node-a".to_owned(),
            rel_path: stored
                .chunks
                .first()
                .map(|entry| entry.rel_path.clone())
                .ok_or("fixture has a chunk")?,
            sha256: "4".repeat(64),
            bytes: 5,
        };
        let trusted = trusted();
        let shared = shared();
        let other = super::super::access::Admission::Scoped(
            std::iter::once("user:other".to_owned()).collect(),
        );
        let viewer = Viewer {
            access: &shared,
            trusted: &trusted,
        };
        let other_viewer = Viewer {
            access: &other,
            trusted: &trusted,
        };
        assert!(state.chunk_eligible(&chunk, &viewer).is_err());
        state.record_bundle(stored)?;
        state.chunk_eligible(&chunk, &viewer)?;
        assert!(state.chunk_eligible(&chunk, &other_viewer).is_err());
        let mut forged = chunk.clone();
        forged.sha256 = "5".repeat(64);
        assert!(state.chunk_eligible(&forged, &viewer).is_err());
        state.advance_barrier(write(head(2, 'a')))?;
        assert!(state.chunk_eligible(&chunk, &viewer).is_err());
        Ok(())
    }

    #[test]
    fn an_oversized_ledger_is_refused_before_it_is_written() -> Result<(), String> {
        let mut state = Ledger::default();
        let scope = crate::parse_scope_id("user:shared").map_err(|error| error.to_string())?;
        state.set_curated(scope, "0".repeat(32))?;
        let encoded = state.encode(MAX_STATE_BYTES)?;
        assert_eq!(
            Ledger::decode(&encoded)?
                .curated("user:shared")
                .map(str::len),
            Some(32)
        );
        assert!(state.encode(encoded.len().saturating_sub(1)).is_err());
        let old = br#"{"schema":"mneme.aspen-relay-state.v2","barriers":{},"bundles":{},"chunks":{},"curated":{}}"#;
        assert!(Ledger::decode(old).is_err_and(|detail| detail.contains("re-push")));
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

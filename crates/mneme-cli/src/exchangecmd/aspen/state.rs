//! Durable relay state: per-scope eligibility barriers, the scope heads each
//! stored bundle declared, and the curator's last curated revision per scope.
//!
//! The state lives in one JSON document under the store's reserved
//! `.aspen-relay` directory (device identifiers may not begin with `.`), is
//! re-read for every request, and is replaced atomically by rename, so a relay
//! restart never forgets a barrier and a torn write never half-applies one.
//! A missing document is an empty state; an unreadable or malformed one refuses
//! every request that depends on it.

use std::io::Read as _;

pub(super) const STATE_DIRECTORY: &str = ".aspen-relay";
const STATE_FILE: &str = "state.json";
const STATE_TEMPORARY: &str = "state.json.tmp";
const MAX_STATE_BYTES: u64 = 8 * 1024 * 1024;
/// Most scope heads one bundle may declare.
pub(super) const MAX_SCOPE_HEADS: usize = 64;
/// Most distinct scopes the relay records barriers or cursors for.
const MAX_TRACKED_SCOPES: usize = 4_096;
/// Most bundles whose declared heads the relay remembers.
const MAX_TRACKED_BUNDLES: usize = 65_536;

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
        if !is_digest_hex(&self.head_digest) {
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

fn is_digest_hex(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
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

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct RelayState {
    #[serde(default)]
    barriers: std::collections::BTreeMap<String, ScopeHead>,
    #[serde(default)]
    bundles: std::collections::BTreeMap<String, Vec<ScopeHead>>,
    #[serde(default)]
    curated: std::collections::BTreeMap<String, String>,
}

impl RelayState {
    /// Read the relay state, treating only an absent document as empty.
    pub(super) fn load(store: &std::path::Path) -> Result<Self, String> {
        let path = state_path(store);
        let file = match std::fs::File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(format!("relay state {}: {error}", path.display())),
        };
        let mut bytes = Vec::new();
        file.take(MAX_STATE_BYTES.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|error| format!("relay state {}: {error}", path.display()))?;
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_STATE_BYTES {
            return Err(format!("relay state exceeds {MAX_STATE_BYTES} bytes"));
        }
        serde_json::from_slice(&bytes).map_err(|error| format!("relay state is malformed: {error}"))
    }

    /// Replace the relay state atomically.
    pub(super) fn save(&self, store: &std::path::Path) -> Result<(), String> {
        let directory = store.join(STATE_DIRECTORY);
        std::fs::create_dir_all(&directory)
            .map_err(|error| format!("create relay state directory: {error}"))?;
        let encoded = serde_json::to_vec_pretty(self)
            .map_err(|error| format!("encode relay state: {error}"))?;
        let temporary = directory.join(STATE_TEMPORARY);
        std::fs::write(&temporary, encoded)
            .map_err(|error| format!("write relay state: {error}"))?;
        std::fs::rename(&temporary, state_path(store))
            .map_err(|error| format!("commit relay state: {error}"))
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

    /// Whether a bundle declaring `heads` clears every recorded barrier.
    ///
    /// With no barrier recorded every bundle is admitted. Once any barrier
    /// exists a bundle must declare its scope heads, and each declared head
    /// must reach its scope's barrier generation.
    pub(super) fn admits(&self, heads: &[ScopeHead]) -> Result<(), String> {
        if self.barriers.is_empty() {
            return Ok(());
        }
        if heads.is_empty() {
            return Err(
                "bundle declares no scope heads while scope barriers are recorded".to_owned(),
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

    /// Remember the heads a stored bundle declared.
    pub(super) fn record_bundle(
        &mut self,
        key: String,
        heads: Vec<ScopeHead>,
    ) -> Result<(), String> {
        if !self.bundles.contains_key(&key) && self.bundles.len() >= MAX_TRACKED_BUNDLES {
            return Err(format!(
                "relay already tracks {MAX_TRACKED_BUNDLES} bundle declarations"
            ));
        }
        self.bundles.insert(key, heads);
        Ok(())
    }

    /// The heads a stored bundle declared; empty when it declared none.
    pub(super) fn bundle_heads(&self, key: &str) -> &[ScopeHead] {
        self.bundles.get(key).map_or(&[], Vec::as_slice)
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

/// The key a stored bundle's declaration is filed under.
pub(super) fn bundle_key(device: &str, rel_path: &str) -> String {
    format!("{device}/{rel_path}")
}

fn state_path(store: &std::path::Path) -> std::path::PathBuf {
    store.join(STATE_DIRECTORY).join(STATE_FILE)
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
    fn a_recorded_barrier_refuses_stale_and_undeclared_bundles() {
        let mut state = RelayState::default();
        assert_eq!(state.admits(&[]), Ok(()));
        assert_eq!(
            state.advance_barrier(head(3, 'a')),
            Ok(BarrierChange::Advanced)
        );
        assert!(state.admits(&[]).is_err());
        assert!(state.admits(&[head(2, 'c')]).is_err());
        assert_eq!(state.admits(&[head(3, 'c')]), Ok(()));
        let mut other = head(1, 'c');
        other.scope = "user:other".to_owned();
        assert_eq!(state.admits(&[other]), Ok(()));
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

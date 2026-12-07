//! Verifiable workspace lineage: when one head descends from another.
//!
//! Every committed workspace revision appends one leaf
//! `(sequence, revision, manifest digest, eligibility generation)` to the
//! workspace's append-only RFC 6962 history tree (`mneme-store`). A
//! [`TreeHead`] (a lineage) names a tree of `treeSize` leaves by its root and carries the
//! audit path proving that the tree's last leaf is exactly one declared
//! head digest, committed at `tipGeneration`; the declared eligibility
//! generation may be higher, since a barrier advances the generation without
//! committing a revision. An [`Ancestry`] is a consistency proof that an older
//! tree is a prefix of a newer one.
//!
//! Together they let the relay decide, without trusting whoever presents
//! them, that a bundle's head descends from a recorded barrier head: the
//! barrier's tree must be a verified prefix of the bundle's tree. A head that
//! is neither the barrier head itself nor proven to descend from it is not
//! eligible, however high its own generation counter.

/// Most sibling digests an inclusion path or consistency proof may carry.
const MAX_PROOF_NODES: usize = 65;
/// Most generations searched back from the current one for the tip leaf's.
const MAX_TIP_GENERATION_SEARCH: u64 = 65_536;

/// A workspace history tree, bound to the head at its tip.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct TreeHead {
    /// Leaves (committed revisions) in the tree (`treeSize` on the wire).
    #[serde(rename = "treeSize")]
    pub(crate) leaf_count: u64,
    /// The tree's 32-byte root, as 64 lowercase hexadecimal digits.
    pub(crate) root: String,
    /// The tip revision, as 32 hexadecimal digits.
    pub(crate) head_revision: String,
    /// The eligibility generation recorded in the tip leaf, at or below the
    /// head's current generation.
    pub(crate) tip_generation: u64,
    /// The inclusion audit path of the tip leaf, leaf to root.
    pub(crate) tip_path: Vec<String>,
}

/// A consistency proof that the tree of `old_leaf_count` leaves (`oldSize`) is
/// a prefix of the tree of `new_leaf_count` leaves (`newSize`).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Ancestry {
    #[serde(rename = "oldSize")]
    pub(crate) old_leaf_count: u64,
    #[serde(rename = "newSize")]
    pub(crate) new_leaf_count: u64,
    pub(crate) nodes: Vec<String>,
}

/// The diagnostic name a digest or proof is reported under.
#[derive(Clone, Copy)]
struct Label(&'static str);

impl std::fmt::Display for Label {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

fn digest_bytes(text: &str, label: Label) -> Result<[u8; 32], String> {
    if !super::manifest::is_digest_hex(text) {
        return Err(format!("{label} must be 64 lowercase hexadecimal digits"));
    }
    super::manifest::decode_hex::<32>(text)
        .ok_or_else(|| format!("{label} must be 64 lowercase hexadecimal digits"))
}

fn proof_nodes(nodes: &[String], label: Label) -> Result<Vec<[u8; 32]>, String> {
    if nodes.len() > MAX_PROOF_NODES {
        return Err(format!(
            "{label} carries {} nodes, exceeding limit {MAX_PROOF_NODES}",
            nodes.len()
        ));
    }
    nodes.iter().map(|node| digest_bytes(node, label)).collect()
}

fn manifest_digest(head_digest: &str) -> Result<mneme_core::ContentDigest, String> {
    mneme_core::ContentDigest::from_parts(
        mneme_core::HashAlgorithm::Sha256,
        mneme_core::EncodingProfile::CanonicalBinaryV1,
        mneme_core::ValueBoundary::Payload,
        digest_bytes(head_digest, Label("head digest"))?,
    )
    .map_err(|detail| format!("head digest: {detail}"))
}

/// The generation the stored tip leaf records: the pinned store does not
/// expose it, so it is recovered from the leaf itself, searching down from
/// the current generation (a barrier advances the generation without a
/// revision, so the two differ only by barriers since the last commit).
///
/// The search is bounded by [`MAX_TIP_GENERATION_SEARCH`]: a workspace with
/// more barrier-only advances than that since its last committed revision
/// has a valid head this relay client cannot place, and the diagnostic says
/// so and how to recover (commit a revision, which records a fresh leaf at
/// the current generation). This fails closed, never open.
fn tip_generation(
    proof: &mneme_store::InclusionProof,
    revision: mneme_core::WorkspaceRevisionId,
    head_digest: &str,
    current: u64,
) -> Result<u64, String> {
    let manifest = manifest_digest(head_digest)?;
    let floor = current.saturating_sub(MAX_TIP_GENERATION_SEARCH);
    (floor..=current)
        .rev()
        .find(|generation| {
            mneme_store::hash_history_leaf(proof.leaf_index, revision, manifest, *generation)
                == proof.leaf_digest
        })
        .ok_or_else(|| {
            format!(
                "the history tip leaf does not record the current head at any eligibility generation from {floor} to {current}: either the workspace moved while it was read (retry), or more than {MAX_TIP_GENERATION_SEARCH} barrier-only generation advances happened since the last committed revision; commit a revision to record a fresh history leaf at the current generation, then retry"
            )
        })
}

impl TreeHead {
    /// The lineage of `workspace`'s current head, with that head.
    ///
    /// The tree head, head digest and tip path are read separately, so the
    /// tip leaf is recomputed from them and checked against the root: a
    /// commit that raced the reads is reported rather than producing a
    /// lineage of another head.
    pub(crate) fn of_workspace(
        workspace: &mneme_store::Workspace,
    ) -> Result<(u64, String, Self), String> {
        let tree = workspace
            .history_tree_head()
            .map_err(|error| format!("history tree head: {error}"))?;
        let digest = workspace
            .head_revision_digest()
            .map_err(|error| format!("head revision digest: {error}"))?
            .to_hex();
        let tip = tree
            .tree_size
            .checked_sub(1)
            .ok_or_else(|| "workspace history is empty".to_owned())?;
        debug_assert!(tree.tree_size >= 1, "a tree with a tip leaf has leaves");
        let proof = workspace
            .history_inclusion_proof(tip, tree.tree_size)
            .map_err(|error| format!("history inclusion proof: {error}"))?;
        let moved = |detail: String| {
            format!("workspace moved while its history head was read ({detail}); retry")
        };
        let tip_generation = tip_generation(
            &proof,
            tree.head_revision,
            &digest,
            tree.eligibility_generation,
        )?;
        debug_assert!(
            tip_generation <= tree.eligibility_generation,
            "the tip generation is searched at or below the head's generation"
        );
        let lineage = Self {
            leaf_count: tree.tree_size,
            root: super::manifest::hex(&tree.root),
            head_revision: tree.head_revision.to_hex(),
            tip_generation,
            tip_path: proof
                .audit_path
                .iter()
                .map(|node| super::manifest::hex(node))
                .collect(),
        };
        lineage
            .binds(tree.eligibility_generation, &digest)
            .map_err(moved)?;
        Ok((tree.eligibility_generation, digest, lineage))
    }

    pub(crate) fn root_bytes(&self) -> Result<[u8; 32], String> {
        digest_bytes(&self.root, Label("lineage root"))
    }

    /// Verify that this tree's last leaf is exactly the head `head_digest`,
    /// committed at [`Self::tip_generation`] no later than `generation`.
    pub(crate) fn binds(&self, generation: u64, head_digest: &str) -> Result<(), String> {
        if generation < self.tip_generation {
            return Err(format!(
                "head generation {generation} is below the lineage tip's generation {}",
                self.tip_generation
            ));
        }
        let tip = self
            .leaf_count
            .checked_sub(1)
            .ok_or_else(|| "lineage names an empty history tree".to_owned())?;
        debug_assert!(
            self.leaf_count >= 1,
            "a tree that has a tip leaf is not empty"
        );
        let revision = mneme_core::WorkspaceRevisionId::from_hex(&self.head_revision)
            .map_err(|_| "lineage head revision must be 32 hexadecimal digits".to_owned())?;
        let proof = mneme_store::InclusionProof {
            leaf_index: tip,
            tree_size: self.leaf_count,
            leaf_digest: mneme_store::hash_history_leaf(
                tip,
                revision,
                manifest_digest(head_digest)?,
                self.tip_generation,
            ),
            audit_path: proof_nodes(&self.tip_path, Label("lineage tip path"))?,
        };
        debug_assert!(
            proof.audit_path.len() <= MAX_PROOF_NODES,
            "proof_nodes bounds the audit path"
        );
        if !proof.verify(self.root_bytes()?) {
            return Err(
                "lineage tip path does not bind the declared head to the lineage root".to_owned(),
            );
        }
        Ok(())
    }
}

impl Ancestry {
    pub(crate) fn from_proof(proof: &mneme_store::ConsistencyProof) -> Self {
        Self {
            old_leaf_count: proof.old_size,
            new_leaf_count: proof.new_size,
            nodes: proof
                .nodes
                .iter()
                .map(|node| super::manifest::hex(node))
                .collect(),
        }
    }

    /// Verify that `older` is a prefix of `newer`.
    pub(crate) fn proves(&self, older: &TreeHead, newer: &TreeHead) -> Result<(), String> {
        if self.old_leaf_count != older.leaf_count || self.new_leaf_count != newer.leaf_count {
            return Err(format!(
                "ancestry proof spans {}..{}, not {}..{}",
                self.old_leaf_count, self.new_leaf_count, older.leaf_count, newer.leaf_count
            ));
        }
        let proof = mneme_store::ConsistencyProof {
            old_size: self.old_leaf_count,
            new_size: self.new_leaf_count,
            nodes: proof_nodes(&self.nodes, Label("ancestry proof"))?,
        };
        if !proof.verify(older.root_bytes()?, newer.root_bytes()?) {
            return Err("ancestry proof does not verify: the histories diverge".to_owned());
        }
        Ok(())
    }

    /// The proof that `workspace`'s first `older.leaf_count` revisions are
    /// `older`, up to `newer`; `None` when this workspace's history does not
    /// contain `older` (another lineage, or not yet reached).
    pub(crate) fn between(
        workspace: &mneme_store::Workspace,
        older: &TreeHead,
        newer: &TreeHead,
    ) -> Option<Self> {
        if older.leaf_count == 0 || older.leaf_count > newer.leaf_count {
            return None;
        }
        let proof = workspace
            .history_consistency_proof(older.leaf_count, newer.leaf_count)
            .ok()?;
        let ancestry = Self::from_proof(&proof);
        ancestry.proves(older, newer).ok().map(|()| ancestry)
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        proof_nodes(&self.nodes, Label("ancestry proof")).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A history tree of `size` leaves whose leaf `i` has generation `i + 1`
    /// and head digest `digests[i]`.
    fn history(
        digests: &[[u8; 32]],
    ) -> Result<(mneme_store::HistoryTreeDb, Vec<[u8; 32]>), String> {
        let tree = mneme_store::HistoryTreeDb::open_in_memory().map_err(|e| e.to_string())?;
        let mut leaves = Vec::with_capacity(digests.len());
        for (index, digest) in digests.iter().enumerate() {
            let sequence = u64::try_from(index).map_err(|e| e.to_string())?;
            let leaf = mneme_store::hash_history_leaf(
                sequence,
                revision()?,
                leaf_manifest(digest)?,
                sequence.saturating_add(1),
            );
            tree.append(sequence, leaf).map_err(|e| e.to_string())?;
            leaves.push(leaf);
        }
        Ok((tree, leaves))
    }

    fn leaf_manifest(digest: &[u8; 32]) -> Result<mneme_core::ContentDigest, String> {
        mneme_core::ContentDigest::from_parts(
            mneme_core::HashAlgorithm::Sha256,
            mneme_core::EncodingProfile::CanonicalBinaryV1,
            mneme_core::ValueBoundary::Payload,
            *digest,
        )
        .map_err(str::to_owned)
    }

    fn revision() -> Result<mneme_core::WorkspaceRevisionId, String> {
        mneme_core::WorkspaceRevisionId::from_hex(&"1".repeat(32)).map_err(str::to_owned)
    }

    fn tree_head_at(
        tree: &mneme_store::HistoryTreeDb,
        leaf_count: u64,
    ) -> Result<TreeHead, String> {
        let tip = leaf_count.saturating_sub(1);
        let proof = tree
            .inclusion_proof(tip, leaf_count)
            .map_err(|e| e.to_string())?;
        Ok(TreeHead {
            leaf_count,
            root: super::super::manifest::hex(
                &tree.root_at(leaf_count).map_err(|e| e.to_string())?,
            ),
            head_revision: revision()?.to_hex(),
            tip_generation: leaf_count,
            tip_path: proof
                .audit_path
                .iter()
                .map(|node| super::super::manifest::hex(node))
                .collect(),
        })
    }

    #[test]
    fn a_tree_head_binds_only_its_tip_head_and_ancestry_only_true_prefixes() -> Result<(), String> {
        let digests = [[0xaa; 32], [0xbb; 32], [0xcc; 32], [0xdd; 32], [0xee; 32]];
        let (tree, _) = history(&digests)?;
        let at_three = tree_head_at(&tree, 3)?;
        let at_five = tree_head_at(&tree, 5)?;
        at_three.binds(3, &super::super::manifest::hex(&[0xcc; 32]))?;
        // A barrier since the tip's commit raises the head's generation.
        at_three.binds(5, &super::super::manifest::hex(&[0xcc; 32]))?;
        assert!(
            at_three
                .binds(3, &super::super::manifest::hex(&[0xdd; 32]))
                .is_err()
        );
        assert!(
            at_three
                .binds(2, &super::super::manifest::hex(&[0xcc; 32]))
                .is_err()
        );
        let mut misdated = at_three.clone();
        misdated.tip_generation = 2;
        assert!(
            misdated
                .binds(3, &super::super::manifest::hex(&[0xcc; 32]))
                .is_err()
        );

        let proof = tree.consistency_proof(3, 5).map_err(|e| e.to_string())?;
        let ancestry = Ancestry::from_proof(&proof);
        ancestry.proves(&at_three, &at_five)?;

        // Another history with the same generation counters but a different
        // head at leaf 3 is not a descendant.
        let forked = [[0xaa; 32], [0xbb; 32], [0x11; 32], [0xdd; 32], [0xee; 32]];
        let (other, _) = history(&forked)?;
        let other_five = tree_head_at(&other, 5)?;
        let other_proof = other.consistency_proof(3, 5).map_err(|e| e.to_string())?;
        assert!(
            Ancestry::from_proof(&other_proof)
                .proves(&at_three, &other_five)
                .is_err()
        );
        assert!(ancestry.proves(&at_three, &other_five).is_err());
        Ok(())
    }
}

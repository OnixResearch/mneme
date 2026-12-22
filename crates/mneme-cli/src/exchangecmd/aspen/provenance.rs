//! Aspen Rising-Tide 6-tier provenance lattice and fail-closed promotion gate.
//!
//! Mirrors `aspen rising-tide` and `rising_tide_promotion_gate.nssa`:
//! - Six strictly ordered provenance tiers (`0..=5`), parsed from `snake_case`.
//! - Non-claims are mandatory: an empty or blank `non_claims` list is always refused.
//! - Anti-substitution: a lower provenance tier can never overwrite or substitute
//!   for a higher existing provenance tier.

use std::fmt;
use std::str::FromStr;

/// Aspen's 6-tier Rising-Tide provenance lattice, ordered from weakest (`0`) to
/// strongest (`5`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub(crate) enum ProvenanceTier {
    LoopbackUnit = 0,
    CassetteReplay = 1,
    DeterministicChaosControlVm = 2,
    FreshPhysicalHost = 3,
    CrossHostLive = 4,
    WorldPromotion = 5,
}

impl ProvenanceTier {
    /// All six provenance tiers in ascending lattice order.
    #[cfg(test)]
    pub(crate) const ALL: [Self; 6] = [
        Self::LoopbackUnit,
        Self::CassetteReplay,
        Self::DeterministicChaosControlVm,
        Self::FreshPhysicalHost,
        Self::CrossHostLive,
        Self::WorldPromotion,
    ];

    /// Numeric lattice rank (`0..=5`).
    pub(crate) const fn rank(self) -> u8 {
        self as u8
    }

    /// Canonical `snake_case` wire name matching `aspen rising-tide`.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::LoopbackUnit => "loopback_unit",
            Self::CassetteReplay => "cassette_replay",
            Self::DeterministicChaosControlVm => "deterministic_chaos_control_vm",
            Self::FreshPhysicalHost => "fresh_physical_host",
            Self::CrossHostLive => "cross_host_live",
            Self::WorldPromotion => "world_promotion",
        }
    }

    /// Parse a canonical `snake_case` tier name; rejects unknown strings.
    pub(crate) fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim() {
            "loopback_unit" => Ok(Self::LoopbackUnit),
            "cassette_replay" => Ok(Self::CassetteReplay),
            "deterministic_chaos_control_vm" => Ok(Self::DeterministicChaosControlVm),
            "fresh_physical_host" => Ok(Self::FreshPhysicalHost),
            "cross_host_live" => Ok(Self::CrossHostLive),
            "world_promotion" => Ok(Self::WorldPromotion),
            other => Err(format!("unknown rising-tide provenance tier {other:?}")),
        }
    }
}

impl fmt::Display for ProvenanceTier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ProvenanceTier {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

/// Read-only evaluation verdict for one Rising-Tide provenance check.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProvenanceVerdict {
    pub(crate) admitted: bool,
    pub(crate) reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) existing_tier: Option<ProvenanceTier>,
    pub(crate) candidate_tier: ProvenanceTier,
    pub(crate) candidate_rank: u8,
    pub(crate) non_claim_count: usize,
}

/// Fail-closed validation of `non_claims`: empty lists and blank entries are
/// always refused.
pub(crate) fn validate_non_claims(non_claims: &[String]) -> Result<usize, String> {
    if non_claims.is_empty() {
        return Err("non_claims must be non-empty".to_owned());
    }
    if non_claims.iter().any(|entry| entry.trim().is_empty()) {
        return Err("non_claims must not contain empty entries".to_owned());
    }
    Ok(non_claims.len())
}

/// Fail-closed anti-substitution check: a lower provenance tier can never
/// overwrite or substitute for a higher existing provenance tier.
pub(crate) fn validate_anti_substitution(
    existing: Option<ProvenanceTier>,
    candidate: ProvenanceTier,
) -> Result<ProvenanceTier, String> {
    if let Some(current) = existing
        && candidate < current
    {
        return Err(format!(
            "anti-substitution denial: candidate {} (tier {}) cannot overwrite higher existing {} (tier {})",
            candidate.as_str(),
            candidate.rank(),
            current.as_str(),
            current.rank()
        ));
    }
    Ok(candidate)
}

/// Evaluate a Rising-Tide provenance transition against both non-claim and
/// anti-substitution invariants.
pub(crate) fn evaluate_rising_tide(
    existing: Option<ProvenanceTier>,
    candidate: ProvenanceTier,
    non_claims: &[String],
) -> Result<ProvenanceVerdict, String> {
    let non_claim_count = validate_non_claims(non_claims)?;
    let effective = validate_anti_substitution(existing, candidate)?;
    Ok(ProvenanceVerdict {
        admitted: true,
        reason: "admitted".to_owned(),
        existing_tier: existing,
        candidate_tier: effective,
        candidate_rank: effective.rank(),
        non_claim_count,
    })
}

/// Read-only `provenance-check` evaluation helper returning a JSON report.
pub(crate) fn provenance_check_json(
    existing: Option<&str>,
    candidate: &str,
    non_claims: &[String],
) -> Result<serde_json::Value, String> {
    let existing_tier = existing.map(ProvenanceTier::parse).transpose()?;
    let candidate_tier = ProvenanceTier::parse(candidate)?;
    let verdict = evaluate_rising_tide(existing_tier, candidate_tier, non_claims)?;
    serde_json::to_value(verdict).map_err(|error| format!("encode provenance verdict: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_six_tiers_round_trip_and_strictly_order() -> Result<(), String> {
        let expected = [
            ("loopback_unit", 0_u8, ProvenanceTier::LoopbackUnit),
            ("cassette_replay", 1_u8, ProvenanceTier::CassetteReplay),
            (
                "deterministic_chaos_control_vm",
                2_u8,
                ProvenanceTier::DeterministicChaosControlVm,
            ),
            (
                "fresh_physical_host",
                3_u8,
                ProvenanceTier::FreshPhysicalHost,
            ),
            ("cross_host_live", 4_u8, ProvenanceTier::CrossHostLive),
            ("world_promotion", 5_u8, ProvenanceTier::WorldPromotion),
        ];
        assert_eq!(ProvenanceTier::ALL.len(), expected.len());
        for (idx, (name, rank, tier)) in expected.iter().enumerate() {
            assert_eq!(ProvenanceTier::ALL[idx], *tier);
            assert_eq!(tier.as_str(), *name);
            assert_eq!(tier.to_string(), *name);
            assert_eq!(tier.rank(), *rank);
            assert_eq!(ProvenanceTier::parse(name)?, *tier);
            assert_eq!(name.parse::<ProvenanceTier>()?, *tier);
        }
        for pair in ProvenanceTier::ALL.windows(2) {
            assert!(pair[0] < pair[1]);
        }
        assert!(ProvenanceTier::parse("unknown_tier").is_err());
        Ok(())
    }

    #[test]
    fn empty_or_blank_non_claims_are_always_refused() {
        let empty: Vec<String> = Vec::new();
        assert!(evaluate_rising_tide(None, ProvenanceTier::LoopbackUnit, &empty).is_err());
        assert!(
            evaluate_rising_tide(
                Some(ProvenanceTier::LoopbackUnit),
                ProvenanceTier::WorldPromotion,
                &empty,
            )
            .is_err()
        );
        let blank = vec!["   ".to_owned()];
        assert!(evaluate_rising_tide(None, ProvenanceTier::FreshPhysicalHost, &blank).is_err());
        let mixed = vec!["advisory-only".to_owned(), "".to_owned()];
        assert!(evaluate_rising_tide(None, ProvenanceTier::CrossHostLive, &mixed).is_err());
    }

    #[test]
    fn lower_tier_cannot_substitute_for_higher_existing_tier() -> Result<(), String> {
        let non_claims = vec!["advisory-platonic-seams-only".to_owned()];
        for existing in ProvenanceTier::ALL {
            for candidate in ProvenanceTier::ALL {
                let outcome = evaluate_rising_tide(Some(existing), candidate, &non_claims);
                if candidate < existing {
                    let err = outcome.expect_err("lower tier must be refused");
                    assert!(err.contains("anti-substitution"), "{err}");
                } else {
                    let verdict = outcome?;
                    assert!(verdict.admitted);
                    assert_eq!(verdict.existing_tier, Some(existing));
                    assert_eq!(verdict.candidate_tier, candidate);
                    assert_eq!(verdict.candidate_rank, candidate.rank());
                    assert_eq!(verdict.non_claim_count, 1);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn provenance_check_json_helper_evaluates_admitted_and_refused() -> Result<(), String> {
        let non_claims = vec!["not-a-production-deploy".to_owned()];
        let ok =
            provenance_check_json(Some("cassette_replay"), "fresh_physical_host", &non_claims)?;
        assert_eq!(ok["admitted"], true);
        assert_eq!(ok["existingTier"], "cassette_replay");
        assert_eq!(ok["candidateTier"], "fresh_physical_host");
        assert_eq!(ok["candidateRank"], 3);
        assert_eq!(ok["nonClaimCount"], 1);

        assert!(
            provenance_check_json(Some("world_promotion"), "cross_host_live", &non_claims).is_err()
        );
        assert!(provenance_check_json(None, "loopback_unit", &[]).is_err());
        Ok(())
    }
}

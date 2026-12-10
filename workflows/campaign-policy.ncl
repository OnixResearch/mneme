# Bounded Mneme implementation campaign policy (Issues #3 & #4).
# Evaluated and contract-checked by Nickel / Lattice whenever workflows/mneme-campaign.ncl is imported.

let PositiveInt = std.contract.from_predicate (fun value =>
  std.is_number value && value > 0 && value % 1 == 0
) in

let NonNegativeInt = std.contract.from_predicate (fun value =>
  std.is_number value && value >= 0 && value % 1 == 0
) in

let BoundedAttempts = std.contract.from_predicate (fun value =>
  std.is_number value && value >= 1 && value <= 10 && value % 1 == 0
) in

let BoundedWallClock = std.contract.from_predicate (fun value =>
  std.is_number value && value >= 60 && value <= 14400 && value % 1 == 0
) in

let BoundedRetryLimit = std.contract.from_predicate (fun value =>
  std.is_number value && value >= 0 && value <= 3 && value % 1 == 0
) in

let ZeroFindings = std.contract.from_predicate (fun value =>
  std.is_number value && value == 0
) in

let MustBeTrue = std.contract.from_predicate (fun value =>
  std.is_bool value && value == true
) in

let MustBeFalse = std.contract.from_predicate (fun value =>
  std.is_bool value && value == false
) in

let BoundedLeaseMinutes = std.contract.from_predicate (fun value =>
  std.is_number value && value >= 5 && value <= 240 && value % 1 == 0
) in

let RequiredProfiles = std.contract.from_predicate (fun value =>
  std.is_array value
  && std.array.length value == 3
  && std.array.elem "rust" value
  && std.array.elem "nix" value
  && std.array.elem "rats" value
) in

let NonEmptyString = std.contract.from_predicate (fun value =>
  std.is_string value && std.string.length value > 0
) in

let CampaignBounds = {
  max_attempts_per_slice | BoundedAttempts,
  max_wall_clock_seconds | BoundedWallClock,
  fail_closed_retry_limit | BoundedRetryLimit,
  slice_readiness_timeout_secs | PositiveInt,
  attempt_timeout_secs | PositiveInt,
  profile_timeout_secs | PositiveInt,
  verdict_timeout_secs | PositiveInt,
} in

let OctetGatePolicy = {
  enabled | MustBeTrue,
  max_findings | ZeroFindings,
  baseline_path | NonEmptyString,
} in

let VerificationPolicy = {
  profile_schema | std.contract.from_predicate (fun v => v == "mneme.verification-profile.v1"),
  required_profiles | RequiredProfiles,
  require_all_profiles | MustBeTrue,
  allow_skipped_profiles | MustBeFalse,
  octet_gate | OctetGatePolicy,
} in

let KilnClaimPolicy = {
  repository | std.contract.from_predicate (fun v => v == "OnixResearch/mneme"),
  require_narrow_scope | MustBeTrue,
  allow_whole_repo_claim | MustBeFalse,
  max_narrow_lease_minutes | BoundedLeaseMinutes,
  allowed_unit_prefixes | Array NonEmptyString,
  release_on_terminal | MustBeTrue,
  escalate_on_conflict | MustBeTrue,
} in

let AdmissionPolicy = {
  slice_schema | std.contract.from_predicate (fun v => v == "mneme.openspec-slice.v1"),
  local_observation_grants_acceptance | MustBeFalse,
  require_core_pin_match | MustBeTrue,
  require_slice_digest_binding | MustBeTrue,
} in

let CampaignPolicy = {
  schema | std.contract.from_predicate (fun v => v == "mneme.campaign-policy.v1"),
  bounds | CampaignBounds,
  verification | VerificationPolicy,
  kiln | KilnClaimPolicy,
  admission | AdmissionPolicy,
} in

(
{
  schema = "mneme.campaign-policy.v1",
  bounds = {
    max_attempts_per_slice = 3,
    max_wall_clock_seconds = 3600,
    fail_closed_retry_limit = 2,
    slice_readiness_timeout_secs = 60,
    attempt_timeout_secs = 1200,
    profile_timeout_secs = 900,
    verdict_timeout_secs = 60,
  },
  verification = {
    profile_schema = "mneme.verification-profile.v1",
    required_profiles = ["rust", "nix", "rats"],
    require_all_profiles = true,
    allow_skipped_profiles = false,
    octet_gate = {
      enabled = true,
      max_findings = 0,
      baseline_path = "octet-baseline.json",
    },
  },
  kiln = {
    repository = "OnixResearch/mneme",
    require_narrow_scope = true,
    allow_whole_repo_claim = false,
    max_narrow_lease_minutes = 60,
    allowed_unit_prefixes = [
      "crates/",
      "scripts/",
      "workflows/",
      "docs/",
      "openspec/",
    ],
    release_on_terminal = true,
    escalate_on_conflict = true,
  },
  admission = {
    slice_schema = "mneme.openspec-slice.v1",
    local_observation_grants_acceptance = false,
    require_core_pin_match = true,
    require_slice_digest_binding = true,
  },
}
) | CampaignPolicy

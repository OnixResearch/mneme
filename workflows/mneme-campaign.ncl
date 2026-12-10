# Typed Lattice Nickel DAG for the bounded Mneme implementation campaign (Issues #1-#4).
#
# Topology:
#   slice_readiness (#1)
#     -> slice_ready_gate [Condition: ready | blocked | archived]
#          |--(blocked)-----------> halt_blocked_slice
#          |--(archived)----------> halt_archived_slice
#          |--(ready)-------------> attempt_worker
#                                     |---> rust_profile (#2) --\
#                                     |---> nix_profile  (#2) ---> merge_profiles [Merge(all)]
#                                     |---> rats_profile (#2) --/
#                                                                     |
#                                                                     v
#                                                             aggregate_verdict
#                                                                     |
#                                                                     v
#                                                             verdict_gate [Condition: pass | fail]
#                                                               |--(pass)--> admit_verdict
#                                                               |--(fail)--> escalate_blocker

let policy = import "campaign-policy.ncl" in

let Port = { id | Number, label | String, type_tag | String } in
let Node = { id | Number, label | String, x | Number, y | Number, input_ports | Array Port, output_ports | Array Port } in
let Edge = { source | Number, target | Number } in
let EnvVar = { key | String, value | String } in
let SecretEnvVar = { name | String, provider | String, key | String, field | Array String, value | optional | Dyn } in
let ConditionBranch = { label | String, predicate | String } in
let SubworkflowInputMapping = { parent_input | String, child_input | String } in
let SubworkflowOutputMapping = { child_output | String, parent_output | String } in
let NodeConfig = {
  node_id | Number,
  kind | String,
  runtime_kind | String | default = "",
  runtime_key | String | default = "",
  effect_policy | String | default = "",
  cache_policy | String | default = "",
  retry_policy | String | default = "",
  artifact_policy | String | default = "",
  command | String | default = "",
  cwd | Array String | default = [],
  env | Array EnvVar | default = [],
  secret_env | Array SecretEnvVar | default = [],
  http_method | String | default = "",
  url | String | default = "",
  headers | Array EnvVar | default = [],
  body | Array String | default = [],
  file_operation | String | default = "",
  file_path | String | default = "",
  file_content | Array String | default = [],
  overwrite | Bool | default = false,
  allowed_roots | Array String | default = [],
  image_path | String | default = "",
  image_allowed_roots | Array String | default = [],
  image_max_bytes | Number | default = 0,
  agent_target | String | default = "",
  agent_prompt | String | default = "",
  agent_prompt_file | Array String | default = [],
  agent_output_mode | String | default = "",
  agent_model_hint | Array String | default = [],
  agent_tool_policy | String | default = "",
  agent_context_refs | Array String | default = [],
  agent_cwd | Array String | default = [],
  agent_session | Array String | default = [],
  condition_branches | Array ConditionBranch | default = [],
  merge_policy | String | default = "",
  merge_required_inputs | Array String | default = [],
  subworkflow_name | String | default = "",
  subworkflow_input_mappings | Array SubworkflowInputMapping | default = [],
  subworkflow_output_mappings | Array SubworkflowOutputMapping | default = [],
  timeout_secs | Number | default = 60,
  pipe_stdin | Bool | default = false,
} in
let Meta = { name | String, description | String, created | String, modified | String } in
let Workflow = { meta | Meta, nodes | Array Node, edges | Array Edge, configs | Array NodeConfig } in

let policy_env = [
  { key = "MNEME_CAMPAIGN_POLICY_SCHEMA", value = policy.schema },
  { key = "MNEME_MAX_ATTEMPTS_PER_SLICE", value = std.to_string policy.bounds.max_attempts_per_slice },
  { key = "MNEME_MAX_WALL_CLOCK_SECONDS", value = std.to_string policy.bounds.max_wall_clock_seconds },
  { key = "MNEME_FAIL_CLOSED_RETRY_LIMIT", value = std.to_string policy.bounds.fail_closed_retry_limit },
  { key = "MNEME_OCTET_MAX_FINDINGS", value = std.to_string policy.verification.octet_gate.max_findings },
  { key = "MNEME_KILN_REPOSITORY", value = policy.kiln.repository },
  { key = "MNEME_KILN_MAX_LEASE_MINUTES", value = std.to_string policy.kiln.max_narrow_lease_minutes },
] in

let shell_config = fun id cmd timeout pipe => {
  node_id = id,
  kind = "shell",
  runtime_kind = "shell",
  runtime_key = "default",
  command = cmd,
  env = policy_env,
  timeout_secs = timeout,
  pipe_stdin = pipe,
} in

let condition_config = fun id branches => {
  node_id = id,
  kind = "condition",
  condition_branches = branches,
  timeout_secs = 0,
  pipe_stdin = false,
} in

let merge_config = fun id merge_pol required_inputs => {
  node_id = id,
  kind = "merge",
  merge_policy = merge_pol,
  merge_required_inputs = required_inputs,
  timeout_secs = 0,
  pipe_stdin = false,
} in

let required_profiles_csv = std.string.join "," policy.verification.required_profiles in

(
{
  meta = {
    name = "mneme-campaign",
    description = "Bounded Mneme implementation campaign: versioned slice readiness, attempt dispatch, parallel Rust/Nix/Rats verification profiles, fail-closed merge verdict, and admission/escalation routing.",
    created = "2026-12-10T00:00:00Z",
    modified = "2026-12-10T00:00:00Z",
  },
  nodes = [
    {
      id = 1,
      label = "slice_readiness",
      x = 0,
      y = 0,
      input_ports = [
        { id = 10, label = "stdin", type_tag = "string" },
      ],
      output_ports = [
        { id = 11, label = "stdout", type_tag = "string" },
        { id = 12, label = "stderr", type_tag = "string" },
        { id = 13, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 2,
      label = "slice_ready_gate",
      x = 24,
      y = 0,
      input_ports = [
        { id = 20, label = "input", type_tag = "string" },
      ],
      output_ports = [
        { id = 21, label = "ready", type_tag = "string" },
        { id = 22, label = "blocked", type_tag = "string" },
        { id = 23, label = "archived", type_tag = "string" },
      ],
    },
    {
      id = 3,
      label = "attempt_worker",
      x = 48,
      y = 0,
      input_ports = [
        { id = 30, label = "stdin", type_tag = "string" },
      ],
      output_ports = [
        { id = 31, label = "stdout", type_tag = "string" },
        { id = 32, label = "stderr", type_tag = "string" },
        { id = 33, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 4,
      label = "rust_profile",
      x = 72,
      y = -12,
      input_ports = [
        { id = 40, label = "stdin", type_tag = "string" },
      ],
      output_ports = [
        { id = 41, label = "stdout", type_tag = "string" },
        { id = 42, label = "stderr", type_tag = "string" },
        { id = 43, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 5,
      label = "nix_profile",
      x = 72,
      y = 0,
      input_ports = [
        { id = 50, label = "stdin", type_tag = "string" },
      ],
      output_ports = [
        { id = 51, label = "stdout", type_tag = "string" },
        { id = 52, label = "stderr", type_tag = "string" },
        { id = 53, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 6,
      label = "rats_profile",
      x = 72,
      y = 12,
      input_ports = [
        { id = 60, label = "stdin", type_tag = "string" },
      ],
      output_ports = [
        { id = 61, label = "stdout", type_tag = "string" },
        { id = 62, label = "stderr", type_tag = "string" },
        { id = 63, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 7,
      label = "merge_profiles",
      x = 96,
      y = 0,
      input_ports = [
        { id = 70, label = "rust", type_tag = "any" },
        { id = 71, label = "nix", type_tag = "any" },
        { id = 72, label = "rats", type_tag = "any" },
      ],
      output_ports = [
        { id = 73, label = "merged", type_tag = "any" },
      ],
    },
    {
      id = 8,
      label = "aggregate_verdict",
      x = 120,
      y = 0,
      input_ports = [
        { id = 80, label = "stdin", type_tag = "any" },
      ],
      output_ports = [
        { id = 81, label = "stdout", type_tag = "string" },
        { id = 82, label = "stderr", type_tag = "string" },
        { id = 83, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 9,
      label = "verdict_gate",
      x = 144,
      y = 0,
      input_ports = [
        { id = 90, label = "input", type_tag = "string" },
      ],
      output_ports = [
        { id = 91, label = "pass", type_tag = "string" },
        { id = 92, label = "fail", type_tag = "string" },
      ],
    },
    {
      id = 10,
      label = "admit_verdict",
      x = 168,
      y = -8,
      input_ports = [
        { id = 100, label = "stdin", type_tag = "string" },
      ],
      output_ports = [
        { id = 101, label = "stdout", type_tag = "string" },
        { id = 102, label = "stderr", type_tag = "string" },
        { id = 103, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 11,
      label = "escalate_blocker",
      x = 168,
      y = 8,
      input_ports = [
        { id = 110, label = "stdin", type_tag = "string" },
      ],
      output_ports = [
        { id = 111, label = "stdout", type_tag = "string" },
        { id = 112, label = "stderr", type_tag = "string" },
        { id = 113, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 12,
      label = "halt_blocked_slice",
      x = 48,
      y = 18,
      input_ports = [
        { id = 120, label = "stdin", type_tag = "string" },
      ],
      output_ports = [
        { id = 121, label = "stdout", type_tag = "string" },
        { id = 122, label = "stderr", type_tag = "string" },
        { id = 123, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 13,
      label = "halt_archived_slice",
      x = 48,
      y = 28,
      input_ports = [
        { id = 130, label = "stdin", type_tag = "string" },
      ],
      output_ports = [
        { id = 131, label = "stdout", type_tag = "string" },
        { id = 132, label = "stderr", type_tag = "string" },
        { id = 133, label = "exit", type_tag = "exitcode" },
      ],
    },
  ],
  edges = [
    { source = 11, target = 20 },
    { source = 21, target = 30 },
    { source = 22, target = 120 },
    { source = 23, target = 130 },
    { source = 31, target = 40 },
    { source = 31, target = 50 },
    { source = 31, target = 60 },
    { source = 41, target = 70 },
    { source = 51, target = 71 },
    { source = 61, target = 72 },
    { source = 73, target = 80 },
    { source = 81, target = 90 },
    { source = 91, target = 100 },
    { source = 92, target = 110 },
  ],
  configs = [
    shell_config
      1
      "if [ -n \"${MNEME_SLICE_CHANGE:-}\" ]; then node scripts/openspec-slice.mjs --change \"$MNEME_SLICE_CHANGE\"; else node scripts/openspec-slice.mjs --all-ready; fi"
      policy.bounds.slice_readiness_timeout_secs
      false,
    condition_config
      2
      [
        { label = "ready", predicate = "contains:\"readiness\": \"ready\"" },
        { label = "blocked", predicate = "contains:\"readiness\": \"blocked\"" },
        { label = "archived", predicate = "contains:\"readiness\": \"archived\"" },
      ],
    shell_config
      3
      "SLICE_PAYLOAD=$(cat); if [ -n \"${MNEME_ATTEMPT_CMD:-}\" ]; then printf '%s' \"$SLICE_PAYLOAD\" | bash -eu -o pipefail -c \"$MNEME_ATTEMPT_CMD\"; else printf '{\"attempt_mode\":\"passthrough\",\"max_attempts_per_slice\":%s,\"kiln_repository\":\"%s\",\"slice\":%s}\\n' \"$MNEME_MAX_ATTEMPTS_PER_SLICE\" \"$MNEME_KILN_REPOSITORY\" \"$SLICE_PAYLOAD\"; fi"
      policy.bounds.attempt_timeout_secs
      true,
    shell_config
      4
      "if [ \"${MNEME_VERIFY_DRY_RUN:-0}\" = \"1\" ]; then node scripts/verify-profile.mjs --profile rust --dry-run; else node scripts/verify-profile.mjs --profile rust --no-fail-exit; fi"
      policy.bounds.profile_timeout_secs
      false,
    shell_config
      5
      "if [ \"${MNEME_VERIFY_DRY_RUN:-0}\" = \"1\" ]; then node scripts/verify-profile.mjs --profile nix --dry-run; else node scripts/verify-profile.mjs --profile nix --no-fail-exit; fi"
      policy.bounds.profile_timeout_secs
      false,
    shell_config
      6
      "if [ \"${MNEME_VERIFY_DRY_RUN:-0}\" = \"1\" ]; then node scripts/verify-profile.mjs --profile rats --dry-run; else node scripts/verify-profile.mjs --profile rats --no-fail-exit; fi"
      policy.bounds.profile_timeout_secs
      false,
    merge_config
      7
      "all"
      policy.verification.required_profiles,
    shell_config
      8
      ("if [ \"${MNEME_VERIFY_DRY_RUN:-0}\" = \"1\" ]; then node scripts/verify-profile.mjs --aggregate-merged --required " ++ required_profiles_csv ++ " --allow-dry-run; else node scripts/verify-profile.mjs --aggregate-merged --required " ++ required_profiles_csv ++ "; fi")
      policy.bounds.verdict_timeout_secs
      true,
    condition_config
      9
      [
        { label = "pass", predicate = "eq:PASS" },
        { label = "fail", predicate = "ne:PASS" },
      ],
    shell_config
      10
      "VERDICT=$(cat); printf '{\"decision\":\"admit_candidate\",\"accepted\":false,\"authority\":\"local-observation-only\",\"verdict\":\"%s\",\"required_profiles\":\"%s\"}\\n' \"$VERDICT\" \"rust,nix,rats\""
      policy.bounds.verdict_timeout_secs
      true,
    shell_config
      11
      "VERDICT=$(cat); printf '{\"decision\":\"escalate_blocker\",\"accepted\":false,\"verdict\":\"%s\",\"fail_closed_retry_limit\":%s,\"action\":\"inspect failed profile receipts and hold admission\"}\\n' \"$VERDICT\" \"$MNEME_FAIL_CLOSED_RETRY_LIMIT\""
      policy.bounds.verdict_timeout_secs
      true,
    shell_config
      12
      "SLICE=$(cat); printf '{\"decision\":\"halt_blocked_slice\",\"accepted\":false,\"reason\":\"slice has unsatisfied blocking dependencies\",\"slice\":%s}\\n' \"$SLICE\""
      policy.bounds.verdict_timeout_secs
      true,
    shell_config
      13
      "SLICE=$(cat); printf '{\"decision\":\"halt_archived_slice\",\"accepted\":false,\"reason\":\"slice is already archived baseline history\",\"slice\":%s}\\n' \"$SLICE\""
      policy.bounds.verdict_timeout_secs
      true,
  ],
}
) | Workflow

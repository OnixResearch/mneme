# Typed Lattice Nickel DAG for autonomous Mneme self-improvement.
#
# Closed-loop topology:
#   self_observe (scripts/self-bench.mjs --ingest)
#     -> propose_target (scripts/propose-self-improve.mjs)
#     -> target_gate [Condition: proposed | idle]
#          |--(idle)-----> halt_idle
#          |--(proposed)-> isolated_worker (CoW mneme branch + worktree)
#                            |---> planning_and_arch_gate --\
#                            |---> rust_and_sdk_gate       ---> merge_oracles [Merge(all)]
#                            |---> self_bench_diff_gate   --/
#                                                             |
#                                                             v
#                                                     aggregate_verdict
#                                                             |
#                                                             v
#                                                     verdict_gate [Condition: pass | fail]
#                                                       |--(pass)--> ratify_and_ratchet
#                                                       |--(fail)--> record_no_go_blocker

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

(
{
  meta = {
    name = "mneme-self-improve",
    description = "Closed-loop autonomous Mneme self-improvement DAG: self-telemetry ingest, epistemic target ranking, isolated CoW branch mutation, multi-oracle fail-closed verification, and ceiling ratification or no-go blocker recording.",
    created = "2026-12-21T00:00:00Z",
    modified = "2026-12-21T00:00:00Z",
  },
  nodes = [
    {
      id = 1,
      label = "self_observe",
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
      label = "propose_target",
      x = 24,
      y = 0,
      input_ports = [
        { id = 20, label = "stdin", type_tag = "string" },
      ],
      output_ports = [
        { id = 21, label = "stdout", type_tag = "string" },
        { id = 22, label = "stderr", type_tag = "string" },
        { id = 23, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 3,
      label = "target_gate",
      x = 48,
      y = 0,
      input_ports = [
        { id = 30, label = "input", type_tag = "string" },
      ],
      output_ports = [
        { id = 31, label = "proposed", type_tag = "string" },
        { id = 32, label = "idle", type_tag = "string" },
      ],
    },
    {
      id = 4,
      label = "isolated_worker",
      x = 72,
      y = 0,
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
      label = "planning_and_arch_gate",
      x = 96,
      y = -12,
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
      label = "rust_and_sdk_gate",
      x = 96,
      y = 0,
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
      label = "self_bench_diff_gate",
      x = 96,
      y = 12,
      input_ports = [
        { id = 70, label = "stdin", type_tag = "string" },
      ],
      output_ports = [
        { id = 71, label = "stdout", type_tag = "string" },
        { id = 72, label = "stderr", type_tag = "string" },
        { id = 73, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 8,
      label = "merge_oracles",
      x = 120,
      y = 0,
      input_ports = [
        { id = 80, label = "planning_arch", type_tag = "any" },
        { id = 81, label = "rust_sdk", type_tag = "any" },
        { id = 82, label = "self_bench", type_tag = "any" },
      ],
      output_ports = [
        { id = 83, label = "merged", type_tag = "any" },
      ],
    },
    {
      id = 9,
      label = "aggregate_verdict",
      x = 144,
      y = 0,
      input_ports = [
        { id = 90, label = "stdin", type_tag = "any" },
      ],
      output_ports = [
        { id = 91, label = "stdout", type_tag = "string" },
        { id = 92, label = "stderr", type_tag = "string" },
        { id = 93, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 10,
      label = "verdict_gate",
      x = 168,
      y = 0,
      input_ports = [
        { id = 100, label = "input", type_tag = "string" },
      ],
      output_ports = [
        { id = 101, label = "pass", type_tag = "string" },
        { id = 102, label = "fail", type_tag = "string" },
      ],
    },
    {
      id = 11,
      label = "ratify_and_ratchet",
      x = 192,
      y = -8,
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
      label = "record_no_go_blocker",
      x = 192,
      y = 8,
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
      label = "halt_idle",
      x = 72,
      y = 18,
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
    { source = 31, target = 40 },
    { source = 32, target = 130 },
    { source = 41, target = 50 },
    { source = 41, target = 60 },
    { source = 41, target = 70 },
    { source = 51, target = 80 },
    { source = 61, target = 81 },
    { source = 71, target = 82 },
    { source = 83, target = 90 },
    { source = 91, target = 100 },
    { source = 101, target = 110 },
    { source = 102, target = 120 },
  ],
  configs = [
    shell_config
      1
      "node scripts/self-bench.mjs --ingest --json"
      policy.bounds.slice_readiness_timeout_secs
      false,
    shell_config
      2
      "MNEME=\"${MNEME_BIN:-/home/brittonr/.local/bin/mneme}\"; mkdir -p .runtime; OUT=$(\"$MNEME\" rsi propose \"${MNEME_PRIMARY_VAULT:-$HOME/.local/share/mneme}\" --code-vault \"${MNEME_CODE_VAULT:-$HOME/.local/share/mneme-fleet-code}\" --repo-root \"$PWD\" --atlas \"${MNEME_ATLAS:-$HOME/.config/mneme/vaults.json}\" --playbooks-vault \"$PWD/.runtime/dogfood-vault\" --aspen-state-root \"${ASPEN_RISING_TIDE_ROOT:-$HOME/.local/state/aspen-rising-tide}\"); printf '%s\\n' \"$OUT\" > .runtime/rsi-current-proposal.json; printf '%s\\n' \"$OUT\""
      policy.bounds.slice_readiness_timeout_secs
      false,
    condition_config
      3
      [
        { label = "proposed", predicate = "contains:\"status\": \"proposed\"" },
        { label = "idle", predicate = "contains:\"status\": \"idle\"" },
      ],
    shell_config
      4
      "TARGET=$(cat); MNEME=\"${MNEME_BIN:-/home/brittonr/.local/bin/mneme}\"; if [ -n \"${MNEME_SELF_IMPROVE_WORKER_CMD:-}\" ]; then printf '%s' \"$TARGET\" | bash -eu -o pipefail -c \"$MNEME_SELF_IMPROVE_WORKER_CMD\"; elif printf '%s' \"$TARGET\" | grep -q '\"kind\": \"loc_ratchet\"'; then FILE=$(printf '%s' \"$TARGET\" | node -e \"const d=JSON.parse(require('fs').readFileSync(0,'utf8')); process.stdout.write(d.filePath||'');\"); if [ \"${MNEME_RSI_APPLY:-0}\" = \"1\" ]; then \"$MNEME\" rsi apply-ratchet --repo-root \"$PWD\" --file \"$FILE\"; else \"$MNEME\" rsi apply-ratchet --repo-root \"$PWD\" --file \"$FILE\" --dry-run; fi; else printf '{\"worker_mode\":\"dry-run\",\"epistemic_layer\":\"proposed\",\"grants_acceptance\":false,\"target\":%s}\\n' \"$TARGET\"; fi"
      policy.bounds.attempt_timeout_secs
      true,
    shell_config
      5
      "MNEME=\"${MNEME_BIN:-/home/brittonr/.local/bin/mneme}\"; if node scripts/check-planning.mjs >/dev/null && \"$MNEME\" check docs/architecture.mneme --strict --json >/dev/null; then printf '{\"oracle\":\"planning_arch\",\"status\":\"PASS\"}\\n'; else printf '{\"oracle\":\"planning_arch\",\"status\":\"FAIL\"}\\n'; fi"
      policy.bounds.profile_timeout_secs
      false,
    shell_config
      6
      "if [ \"${MNEME_VERIFY_DRY_RUN:-0}\" = \"1\" ]; then printf '{\"oracle\":\"rust_sdk\",\"status\":\"PASS\",\"dry_run\":true}\\n'; elif cargo clippy --locked -p mneme-notes -p mneme-build-info -p mneme-app -p mneme-cli -p mneme-eval -p mneme-tablet --all-targets -- -D warnings && just test-sdks; then printf '{\"oracle\":\"rust_sdk\",\"status\":\"PASS\"}\\n'; else printf '{\"oracle\":\"rust_sdk\",\"status\":\"FAIL\"}\\n'; fi"
      policy.bounds.profile_timeout_secs
      false,
    shell_config
      7
      "if [ -n \"${MNEME_SELF_BENCH_BASELINE:-}\" ]; then if node scripts/self-bench.mjs --compare \"$MNEME_SELF_BENCH_BASELINE\" --json >/dev/null; then printf '{\"oracle\":\"self_bench\",\"status\":\"PASS\"}\\n'; else printf '{\"oracle\":\"self_bench\",\"status\":\"FAIL\"}\\n'; fi; elif node scripts/self-bench.mjs --json >/dev/null; then printf '{\"oracle\":\"self_bench\",\"status\":\"PASS\"}\\n'; else printf '{\"oracle\":\"self_bench\",\"status\":\"FAIL\"}\\n'; fi"
      policy.bounds.profile_timeout_secs
      false,
    merge_config
      8
      "all"
      ["planning_arch", "rust_sdk", "self_bench"],
    shell_config
      9
      "MERGED=$(cat); if printf '%s' \"$MERGED\" | grep -q '\"FAIL\"'; then printf 'FAIL\\n'; else printf 'PASS\\n'; fi"
      policy.bounds.verdict_timeout_secs
      true,
    condition_config
      10
      [
        { label = "pass", predicate = "contains:PASS" },
        { label = "fail", predicate = "contains:FAIL" },
      ],
    shell_config
      11
      "MNEME=\"${MNEME_BIN:-/home/brittonr/.local/bin/mneme}\"; PROP=.runtime/rsi-current-proposal.json; TID=$(node -e \"const fs=require('fs'); const d=fs.existsSync(process.argv[1])?JSON.parse(fs.readFileSync(process.argv[1],'utf8')):{}; process.stdout.write(d.targetId||'rsi-unknown');\" \"$PROP\"); KIND=$(node -e \"const fs=require('fs'); const d=fs.existsSync(process.argv[1])?JSON.parse(fs.readFileSync(process.argv[1],'utf8')):{}; process.stdout.write(d.kind||'loc_ratchet');\" \"$PROP\"); TITLE=$(node -e \"const fs=require('fs'); const d=fs.existsSync(process.argv[1])?JSON.parse(fs.readFileSync(process.argv[1],'utf8')):{}; process.stdout.write(d.title||'Verified RSI generation');\" \"$PROP\"); \"$MNEME\" rsi record --target-id \"$TID\" --kind \"$KIND\" --verdict pass --repo-root \"$PWD\" --vault \"$PWD/.runtime/dogfood-vault\" --aspen-state-root \"${ASPEN_RISING_TIDE_ROOT:-$HOME/.local/state/aspen-rising-tide}\" --summary \"$TITLE\""
      policy.bounds.verdict_timeout_secs
      true,
    shell_config
      12
      "MNEME=\"${MNEME_BIN:-/home/brittonr/.local/bin/mneme}\"; PROP=.runtime/rsi-current-proposal.json; TID=$(node -e \"const fs=require('fs'); const d=fs.existsSync(process.argv[1])?JSON.parse(fs.readFileSync(process.argv[1],'utf8')):{}; process.stdout.write(d.targetId||'rsi-unknown');\" \"$PROP\"); KIND=$(node -e \"const fs=require('fs'); const d=fs.existsSync(process.argv[1])?JSON.parse(fs.readFileSync(process.argv[1],'utf8')):{}; process.stdout.write(d.kind||'loc_ratchet');\" \"$PROP\"); \"$MNEME\" rsi record --target-id \"$TID\" --kind \"$KIND\" --verdict no-go --repo-root \"$PWD\" --summary \"Oracle gate failed; recorded fail-closed no_go blocker at HEAD\""
      policy.bounds.verdict_timeout_secs
      true,
    shell_config
      13
      "PROPOSAL=$(cat); printf '{\"decision\":\"halt_idle\",\"accepted\":false,\"reason\":\"no unblocked self-improvement targets remaining\",\"proposal\":%s}\\n' \"$PROPOSAL\""
      policy.bounds.verdict_timeout_secs
      true,
  ],
}
) | Workflow

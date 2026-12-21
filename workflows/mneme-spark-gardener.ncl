# Typed Lattice Nickel DAG for automatic Mneme Spark & Link Gardening across
# the Vault Atlas.
#
# Topology:
#   curate_incremental (mneme miner curate --enable-curator --incremental --atlas ...)
#     -> scan_sparks (mneme explore sparks scan --atlas ... --record-seen --inbox-adoc ...)
#     -> novelty_gate [Condition: has_new | idle]
#          |--(has_new)--> publish_digest
#          |--(idle)-----> halt_idle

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

let default_env = [
  { key = "MNEME_SPARK_GARDENER_SCHEMA", value = "mneme.spark-gardener.v1" },
  { key = "MNEME_SPARK_LIMIT", value = "8" },
] in

let shell_config = fun id cmd timeout pipe => {
  node_id = id,
  kind = "shell",
  runtime_kind = "shell",
  runtime_key = "default",
  command = cmd,
  env = default_env,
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

(
{
  meta = {
    name = "mneme-spark-gardener",
    description = "Automatic Mneme spark and link gardener DAG: incremental cross-vault link curation (strictly proposed-only), delta-only Swanson ABC / tension-bridge / cross-vault spark scan, novelty gating, and living AsciiDoc Spark Inbox update.",
    created = "2026-12-21T00:00:00Z",
    modified = "2026-12-21T00:00:00Z",
  },
  nodes = [
    {
      id = 1,
      label = "curate_incremental",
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
      label = "scan_sparks",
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
      label = "novelty_gate",
      x = 48,
      y = 0,
      input_ports = [
        { id = 30, label = "input", type_tag = "string" },
      ],
      output_ports = [
        { id = 31, label = "has_new", type_tag = "string" },
        { id = 32, label = "idle", type_tag = "string" },
      ],
    },
    {
      id = 4,
      label = "publish_digest",
      x = 72,
      y = -8,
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
      label = "halt_idle",
      x = 72,
      y = 8,
      input_ports = [
        { id = 50, label = "stdin", type_tag = "string" },
      ],
      output_ports = [
        { id = 51, label = "stdout", type_tag = "string" },
        { id = 52, label = "stderr", type_tag = "string" },
        { id = 53, label = "exit", type_tag = "exitcode" },
      ],
    },
  ],
  edges = [
    { source = 11, target = 20 },
    { source = 21, target = 30 },
    { source = 31, target = 40 },
    { source = 32, target = 50 },
  ],
  configs = [
    shell_config
      1
      "MNEME=\"${MNEME_BIN:-/home/brittonr/.local/bin/mneme}\"; VAULT=\"${MNEME_PRIMARY_VAULT:-$HOME/.local/share/mneme}\"; ATLAS=\"${MNEME_ATLAS:-$HOME/.config/mneme/vaults.json}\"; SCOPE=\"${MNEME_CURATE_SCOPE:-project:rsi-lab}\"; if [ \"${MNEME_CURATE_APPLY:-0}\" = \"1\" ]; then \"$MNEME\" miner curate \"$VAULT\" --scope \"$SCOPE\" --enable-curator --incremental --atlas \"$ATLAS\" --max-proposals 16; else \"$MNEME\" miner curate \"$VAULT\" --scope \"$SCOPE\" --enable-curator --incremental --atlas \"$ATLAS\" --max-proposals 16 --dry-run; fi"
      180
      false,
    shell_config
      2
      "MNEME=\"${MNEME_BIN:-/home/brittonr/.local/bin/mneme}\"; VAULT=\"${MNEME_PRIMARY_VAULT:-$HOME/.local/share/mneme}\"; ATLAS=\"${MNEME_ATLAS:-$HOME/.config/mneme/vaults.json}\"; STATE=\"${MNEME_SPARKS_STATE:-$HOME/.local/state/mneme/sparks-state.json}\"; INBOX=\"${MNEME_SPARKS_INBOX:-$HOME/.local/state/mneme/sparks-inbox.adoc}\"; CODE_ARG=\"\"; if [ -n \"${MNEME_CODE_VAULT:-}\" ] && [ -d \"${MNEME_CODE_VAULT}\" ]; then CODE_ARG=\"--code-vault ${MNEME_CODE_VAULT}\"; fi; OUT=$(\"$MNEME\" explore sparks scan \"$VAULT\" --atlas \"$ATLAS\" --limit \"${MNEME_SPARK_LIMIT:-8}\" --max-per-key \"${MNEME_SPARK_MAX_PER_KEY:-2}\" $CODE_ARG --state-file \"$STATE\" --inbox-adoc \"$INBOX\" --record-seen); if printf '%s' \"$OUT\" | grep -q '\"newCount\": 0'; then printf '{\"status\":\"idle\",\"scan\":%s}\\n' \"$OUT\"; else printf '{\"status\":\"has_new\",\"scan\":%s}\\n' \"$OUT\"; fi"
      180
      false,
    condition_config
      3
      [
        { label = "has_new", predicate = "contains:\"status\":\"has_new\"" },
        { label = "idle", predicate = "contains:\"status\":\"idle\"" },
      ],
    shell_config
      4
      "SCAN=$(cat); printf '{\"status\":\"sparks_published\",\"epistemic_layer\":\"proposed\",\"scan\":%s}\\n' \"$SCAN\""
      30
      true,
    shell_config
      5
      "SCAN=$(cat); printf '{\"status\":\"idle\",\"reason\":\"no net-new sparks since last revision\",\"scan\":%s}\\n' \"$SCAN\""
      30
      true,
  ],
}
) | Workflow

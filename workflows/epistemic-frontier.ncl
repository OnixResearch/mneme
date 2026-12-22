# Typed Lattice Nickel DAG for Expected Information Gain (`EIG`) Epistemic
# Frontier scheduling (`mneme explore eig`) with Aspen Rising-Tide receipt emission.
#
# Topology:
#   compute_eig (mneme explore eig on primary vault + fleet code vault + Aspen provenance)
#     -> eig_gate [Condition: actionable | converged]
#          |--(actionable)--> emit_agenda_and_aspen_receipt
#          |--(converged)---> halt_converged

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
  { key = "MNEME_EIG_SCHEMA", value = "mneme.epistemic-frontier.v1" },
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
    name = "epistemic-frontier",
    description = "Expected Information Gain (EIG) Epistemic Frontier Scheduler DAG: fuses vault frontier tensions/bridges, Platonic code contagion/proof-transfer gaps, and Aspen Rising-Tide provenance gaps into a ranked agenda.",
    created = "2026-12-22T00:00:00Z",
    modified = "2026-12-22T00:00:00Z",
  },
  nodes = [
    {
      id = 1,
      label = "compute_eig",
      x = 0,
      y = 0,
      input_ports = [ { id = 10, label = "stdin", type_tag = "string" } ],
      output_ports = [
        { id = 11, label = "stdout", type_tag = "string" },
        { id = 12, label = "stderr", type_tag = "string" },
        { id = 13, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 2,
      label = "eig_gate",
      x = 28,
      y = 0,
      input_ports = [ { id = 20, label = "input", type_tag = "string" } ],
      output_ports = [
        { id = 21, label = "actionable", type_tag = "string" },
        { id = 22, label = "converged", type_tag = "string" },
      ],
    },
    {
      id = 3,
      label = "emit_agenda_and_aspen_receipt",
      x = 56,
      y = -8,
      input_ports = [ { id = 30, label = "stdin", type_tag = "string" } ],
      output_ports = [
        { id = 31, label = "stdout", type_tag = "string" },
        { id = 32, label = "stderr", type_tag = "string" },
        { id = 33, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 4,
      label = "halt_converged",
      x = 56,
      y = 8,
      input_ports = [ { id = 40, label = "stdin", type_tag = "string" } ],
      output_ports = [
        { id = 41, label = "stdout", type_tag = "string" },
        { id = 42, label = "stderr", type_tag = "string" },
        { id = 43, label = "exit", type_tag = "exitcode" },
      ],
    },
  ],
  edges = [
    { source = 11, target = 20 },
    { source = 21, target = 30 },
    { source = 22, target = 40 },
  ],
  configs = [
    shell_config
      1
      "MNEME=\"${MNEME_BIN:-/home/brittonr/.local/bin/mneme}\"; VAULT=\"${MNEME_VAULT:-$HOME/.local/share/mneme}\"; CODE_VAULT=\"${MNEME_CODE_VAULT:-$HOME/.local/share/mneme-fleet-code}\"; ATLAS=\"${MNEME_ATLAS:-$HOME/.config/mneme/vaults.json}\"; ASPEN_STATE=\"${ASPEN_RISING_TIDE_ROOT:-$HOME/.local/state/aspen-rising-tide}\"; EXTRA=\"\"; if [ -d \"$CODE_VAULT\" ]; then EXTRA=\"$EXTRA --code-vault $CODE_VAULT\"; fi; if [ -f \"$ATLAS\" ]; then EXTRA=\"$EXTRA --atlas $ATLAS\"; fi; if [ -d \"$ASPEN_STATE\" ]; then EXTRA=\"$EXTRA --aspen-state-root $ASPEN_STATE\"; fi; OUT=$(\"$MNEME\" explore eig \"$VAULT\" $EXTRA --limit 16); if printf '%s' \"$OUT\" | grep -q '\"agenda\":\\[\\]\\|\"agenda\": \\[\\]'; then printf '{\"status\":\"converged\",\"eig\":%s}\\n' \"$OUT\"; else printf '{\"status\":\"actionable\",\"eig\":%s}\\n' \"$OUT\"; fi"
      120
      false,
    condition_config
      2
      [
        { label = "actionable", predicate = "contains:\"status\":\"actionable\"" },
        { label = "converged", predicate = "contains:\"status\":\"converged\"" },
      ],
    shell_config
      3
      "REPORT=$(cat); STATE_DIR=\"$HOME/.local/state/mneme\"; ASPEN=\"${ASPEN_BIN:-/home/brittonr/.local/bin/aspen}\"; ASPEN_STATE=\"${ASPEN_RISING_TIDE_ROOT:-$HOME/.local/state/aspen-rising-tide}\"; mkdir -p \"$STATE_DIR\" \"$ASPEN_STATE\"; OUT_FILE=\"$STATE_DIR/epistemic-frontier-latest.json\"; printf '%s\\n' \"$REPORT\" > \"$OUT_FILE\"; if [ -x \"$ASPEN\" ]; then REV=$(git -C \"${ONIX_GIT_ROOT:-$HOME/git/OnixResearch}/mneme\" rev-parse HEAD 2>/dev/null || echo unknown); GEN=$(b3sum --no-names \"$OUT_FILE\" 2>/dev/null || sha256sum \"$OUT_FILE\" | cut -d' ' -f1); \"$ASPEN\" rising-tide emit --state-root \"$ASPEN_STATE\" --repo OnixResearch/mneme --git-rev \"$REV\" --host \"$(hostname)\" --arch \"$(uname -m)\" --generation-blake3 \"$GEN\" --provenance loopback_unit --status verified --non-claim 'advisory-eig-frontier-schedule-only' --json >/dev/null 2>&1 || true; fi; printf '{\"status\":\"agenda_emitted\",\"path\":\"%s\",\"aspen_state\":\"%s\"}\\n' \"$OUT_FILE\" \"$ASPEN_STATE\""
      30
      true,
    shell_config
      4
      "printf '{\"status\":\"converged\",\"reason\":\"no actionable EIG agenda items\"}\\n'"
      30
      true,
  ],
}
) | Workflow

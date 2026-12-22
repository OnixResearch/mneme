# Typed Lattice Nickel DAG for live multi-repo fleet code-graph synchronization,
# cross-repo Vein clone ingestion, cargo-octet oracle ingestion, and Platonic
# Rising-Tide seam/duplication analysis on `onix-fleet-code`.
#
# Topology:
#   index_fleet_incremental (mneme code index across 7 core OnixResearch repos)
#     -> ingest_vein_clones (vein cross-repo scan -> mneme code import-clones)
#     -> ingest_octet_oracles (cargo-octet guard -> mneme code ingest-oracle)
#     -> analyze_platonic (mneme explore platonic on onix-fleet-code)
#     -> platonic_gate [Condition: has_findings | clean]
#          |--(has_findings)--> emit_platonic_digest
#          |--(clean)---------> halt_clean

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
  { key = "MNEME_FLEET_CODE_SCHEMA", value = "mneme.fleet-code-graph.v1" },
  { key = "MNEME_CODE_SCOPE", value = "project:onix-code" },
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
    name = "fleet-code-graph",
    description = "Live multi-repo fleet code-graph DAG: incremental indexing of the 7 core OnixResearch repos into onix-fleet-code, cross-repo Vein clone ingestion, cargo-octet oracle ingestion, and Platonic Rising-Tide analysis.",
    created = "2026-12-22T00:00:00Z",
    modified = "2026-12-22T00:00:00Z",
  },
  nodes = [
    {
      id = 1,
      label = "index_fleet_incremental",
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
      label = "ingest_vein_clones",
      x = 24,
      y = 0,
      input_ports = [ { id = 20, label = "stdin", type_tag = "string" } ],
      output_ports = [
        { id = 21, label = "stdout", type_tag = "string" },
        { id = 22, label = "stderr", type_tag = "string" },
        { id = 23, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 3,
      label = "ingest_octet_oracles",
      x = 48,
      y = 0,
      input_ports = [ { id = 30, label = "stdin", type_tag = "string" } ],
      output_ports = [
        { id = 31, label = "stdout", type_tag = "string" },
        { id = 32, label = "stderr", type_tag = "string" },
        { id = 33, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 4,
      label = "analyze_platonic",
      x = 72,
      y = 0,
      input_ports = [ { id = 40, label = "stdin", type_tag = "string" } ],
      output_ports = [
        { id = 41, label = "stdout", type_tag = "string" },
        { id = 42, label = "stderr", type_tag = "string" },
        { id = 43, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 5,
      label = "platonic_gate",
      x = 96,
      y = 0,
      input_ports = [ { id = 50, label = "input", type_tag = "string" } ],
      output_ports = [
        { id = 51, label = "has_findings", type_tag = "string" },
        { id = 52, label = "clean", type_tag = "string" },
      ],
    },
    {
      id = 6,
      label = "emit_platonic_digest",
      x = 120,
      y = -8,
      input_ports = [ { id = 60, label = "stdin", type_tag = "string" } ],
      output_ports = [
        { id = 61, label = "stdout", type_tag = "string" },
        { id = 62, label = "stderr", type_tag = "string" },
        { id = 63, label = "exit", type_tag = "exitcode" },
      ],
    },
    {
      id = 7,
      label = "halt_clean",
      x = 120,
      y = 8,
      input_ports = [ { id = 70, label = "stdin", type_tag = "string" } ],
      output_ports = [
        { id = 71, label = "stdout", type_tag = "string" },
        { id = 72, label = "stderr", type_tag = "string" },
        { id = 73, label = "exit", type_tag = "exitcode" },
      ],
    },
  ],
  edges = [
    { source = 11, target = 20 },
    { source = 21, target = 30 },
    { source = 31, target = 40 },
    { source = 41, target = 50 },
    { source = 51, target = 60 },
    { source = 52, target = 70 },
  ],
  configs = [
    shell_config
      1
      "MNEME=\"${MNEME_BIN:-/home/brittonr/.local/bin/mneme}\"; VAULT=\"${MNEME_CODE_VAULT:-$HOME/.local/share/mneme-fleet-code}\"; SCOPE=\"${MNEME_CODE_SCOPE:-project:onix-code}\"; BASE=\"${ONIX_GIT_ROOT:-$HOME/git/OnixResearch}\"; for r in mneme mneme-core kiln cairn lattice octet campaign; do if [ -d \"$BASE/$r/.git\" ]; then \"$MNEME\" code index \"$VAULT\" \"$BASE/$r\" --scope \"$SCOPE\" --repo \"OnixResearch/$r\" >/dev/null; fi; done; printf '{\"status\":\"indexed\",\"vault\":\"%s\"}\\n' \"$VAULT\""
      300
      false,
    shell_config
      2
      "MNEME=\"${MNEME_BIN:-/home/brittonr/.local/bin/mneme}\"; VEIN=\"${VEIN_BIN:-/home/brittonr/.local/bin/vein}\"; VAULT=\"${MNEME_CODE_VAULT:-$HOME/.local/share/mneme-fleet-code}\"; SCOPE=\"${MNEME_CODE_SCOPE:-project:onix-code}\"; BASE=\"${ONIX_GIT_ROOT:-$HOME/git/OnixResearch}\"; TMP=\"${XDG_RUNTIME_DIR:-/tmp}/vein-fleet-clones.json\"; if [ -x \"$VEIN\" ]; then \"$VEIN\" --json --cross-repo-only \"$BASE/mneme\" \"$BASE/mneme-core\" \"$BASE/kiln\" \"$BASE/cairn\" \"$BASE/lattice\" \"$BASE/octet\" > \"$TMP\" 2>/dev/null && \"$MNEME\" code import-clones \"$VAULT\" \"$TMP\" --scope \"$SCOPE\" || true; fi; printf '{\"status\":\"vein_done\"}\\n'"
      300
      false,
    shell_config
      3
      "MNEME=\"${MNEME_BIN:-/home/brittonr/.local/bin/mneme}\"; OCTET=\"${OCTET_BIN:-$HOME/git/OnixResearch/octet/target/release/cargo-octet}\"; VAULT=\"${MNEME_CODE_VAULT:-$HOME/.local/share/mneme-fleet-code}\"; SCOPE=\"${MNEME_CODE_SCOPE:-project:onix-code}\"; BASE=\"${ONIX_GIT_ROOT:-$HOME/git/OnixResearch}\"; TMP=\"${XDG_RUNTIME_DIR:-/tmp}/octet-fleet-guard.json\"; if [ -x \"$OCTET\" ]; then for r in mneme mneme-core kiln cairn lattice octet; do if [ -d \"$BASE/$r/crates\" ] || [ -d \"$BASE/$r/src\" ]; then (cd \"$BASE/$r\" && \"$OCTET\" guard --json > \"$TMP\" 2>/dev/null) && \"$MNEME\" code ingest-oracle \"$VAULT\" \"$TMP\" --kind cargo-octet --scope \"$SCOPE\" --repo \"OnixResearch/$r\" || true; fi; done; fi; printf '{\"status\":\"octet_done\"}\\n'"
      300
      false,
    shell_config
      4
      "MNEME=\"${MNEME_BIN:-/home/brittonr/.local/bin/mneme}\"; VAULT=\"${MNEME_CODE_VAULT:-$HOME/.local/share/mneme-fleet-code}\"; ATLAS=\"${MNEME_ATLAS:-$HOME/.config/mneme/vaults.json}\"; OUT=$(\"$MNEME\" explore platonic \"$VAULT\" --atlas \"$ATLAS\" --limit 16 --json); if printf '%s' \"$OUT\" | grep -q '\"earned_platonic_forms\": \\[\\]'; then printf '{\"status\":\"clean\",\"platonic\":%s}\\n' \"$OUT\"; else printf '{\"status\":\"has_findings\",\"platonic\":%s}\\n' \"$OUT\"; fi"
      120
      false,
    condition_config
      5
      [
        { label = "has_findings", predicate = "contains:\"status\":\"has_findings\"" },
        { label = "clean", predicate = "contains:\"status\":\"clean\"" },
      ],
    shell_config
      6
      "REPORT=$(cat); STATE_DIR=\"$HOME/.local/state/mneme\"; ASPEN=\"${ASPEN_BIN:-/home/brittonr/.local/bin/aspen}\"; ASPEN_STATE=\"${ASPEN_RISING_TIDE_ROOT:-$HOME/.local/state/aspen-rising-tide}\"; mkdir -p \"$STATE_DIR\" \"$ASPEN_STATE\"; OUT_FILE=\"$STATE_DIR/fleet-platonic-latest.json\"; printf '%s\\n' \"$REPORT\" > \"$OUT_FILE\"; if [ -x \"$ASPEN\" ]; then REV=$(git -C \"${ONIX_GIT_ROOT:-$HOME/git/OnixResearch}/mneme\" rev-parse HEAD 2>/dev/null || echo unknown); GEN=$(b3sum --no-names \"$OUT_FILE\" 2>/dev/null || sha256sum \"$OUT_FILE\" | cut -d' ' -f1); \"$ASPEN\" rising-tide emit --state-root \"$ASPEN_STATE\" --repo OnixResearch/mneme --git-rev \"$REV\" --host \"$(hostname)\" --arch \"$(uname -m)\" --generation-blake3 \"$GEN\" --provenance mneme-platonic-fleet-code --status pass --non-claim 'advisory-platonic-seams-only' --json >/dev/null 2>&1 || true; fi; printf '{\"status\":\"platonic_digest_written\",\"path\":\"%s\",\"aspen_state\":\"%s\"}\\n' \"$OUT_FILE\" \"$ASPEN_STATE\""
      30
      true,
    shell_config
      7
      "printf '{\"status\":\"clean\",\"reason\":\"no platonic forms or contagion sparks\"}\\n'"
      30
      true,
  ],
}
) | Workflow

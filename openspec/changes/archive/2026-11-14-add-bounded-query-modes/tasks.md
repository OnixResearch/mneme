# Tasks

- [x] 1.1 Add engine-neutral explicit modes, query-variable roles, mode-specific
  result types, finite-variable validation, and request/profile/rule/image/order
  protocol identities. Verify with `mneme-prolog` unit tests for variable
  declarations and
  `protocol_identities_bind_profile_rule_order_variables_and_image_order`.
- [x] 1.2 Implement complete-goal first-result search, ground truth semantics,
  ordered enumeration, unique ordered collection, typed readback, exact-cap
  exhaustiveness, and duplicate-evidence separation. Verify against Scryer with
  `ground_test_distinguishes_true_false_and_incomplete_unknown`,
  `find_one_searches_the_complete_qualifying_goal`, and
  `enumerate_and_collect_report_duplicate_and_capped_bindings_truthfully`.
- [x] 1.3 Bound nonblocking stdout/stderr production, count derivations for
  enumeration and unique frames for collection, preserve stop precedence, and
  verify process-group teardown. Run worker tests
  `stderr_flood_is_stopped_during_production`,
  `solution_flood_is_stopped_at_the_solution_limit`,
  `collect_counts_unique_binding_frames_during_production`,
  `timeout_terminates_the_whole_group`,
  `cancellation_terminates_the_running_worker`, and
  `cancellation_and_timeout_causes_survive_output_limit_observations`.
- [x] 1.4 Expose `reason.query` through `ApiCommand`/`ApiService`, typed response
  mapping, capability discovery, CLI mode selection, and the generic MCP
  command path without adding a second endpoint. Verify with the API test
  `reason_query_uses_authorized_immutable_api_path_and_serializes_identity`,
  CLI test `memory_prove_returns_the_advertised_real_engine_shape_for_every_mode`,
  `memory_prove_can_keep_a_local_goal_variable_out_of_readback`, and the
  generic-MCP `reason.query` parity regression.
- [x] 1.5 Add engine/API/CLI/MCP regressions for all four modes, variable
  validation, qualifying search, identities, duplicates, exact/capped corpora,
  malformed output, disabled behavior, and unchanged canonical state. Run the
  relevant `mneme-prolog` integration, `mneme-api` API, and `mneme-cli` CLI
  targets; run the generic MCP regression through its child-process harness.
- [x] 1.6 Update the Prolog evaluation record and add the focused OpenSpec delta.
  Verify package structure and requirements with
  `node scripts/openspec.mjs validate --all --strict --no-interactive`.
- [x] 1.7 Run engine and application regression suites, all four modes against
  the pinned real Scryer worker, and the parent-owned source-bound OpenSpec/Nix
  gates; attach only observed receipts before archiving.

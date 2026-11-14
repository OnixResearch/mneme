//! Public API boundary cases for opt-in semantic recall.
//!
//! These cases exercise only the honest unavailable/refusal/fallback paths. No
//! model, synthetic vector, or quality claim is involved; the fallback case
//! proves its lexical control is independently reachable through the API.

pub const SUITE_ID: &str = "recall/semantic";
pub const CAPABILITY: &str = "semantic-retrieval";
const CONTROL_TEXT: &str = "Cedar SQLite Kestrel release control remains reachable lexically.";

/// The case ids this executor implements; parent registries may bind them.
pub const CASE_IDS: &[&str] = &[
    "semantic-unavailable-does-not-claim-model",
    "semantic-no-fallback-refuses",
    "semantic-fallback-is-lexical-with-reachable-control",
];

/// Export this runner for the parent-owned suite registry.
pub const EXECUTOR: crate::suites::Executor = execute;

struct Harness {
    _temp: tempfile::TempDir,
    service: mneme_api::ApiService,
}

impl Harness {
    fn new() -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        let root = temp.path().join("workspace");
        let scope = project_scope()?;
        let config = mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_000),
            )),
            Box::new(mneme_store::NoFaults),
        );
        let mut workspace =
            mneme_store::Workspace::create(&root, config).map_err(|error| error.to_string())?;
        let episode = mneme_memory::build_episode(
            mneme_core::RecordId::from_bytes([0x41; 16]),
            mneme_core::RevisionId::from_bytes([0x42; 16]),
            &scope,
            mneme_memory::EpisodeOptions {
                actor: "semantic-evaluation",
                episode_type: "control",
                occurred: mneme_core::ValidTime::always(),
                summary: CONTROL_TEXT,
                source: None,
                related: &[],
            },
        );
        mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
            .commit(mneme_memory::Batch {
                actor: "semantic-evaluation".to_owned(),
                scope,
                idempotency_key: "semantic-lexical-control".to_owned(),
                records: vec![episode],
                source_blobs: Vec::new(),
                publications: Vec::new(),
            })
            .map_err(|error| error.to_string())?;
        drop(workspace);

        let session_path = temp.path().join("session.json");
        let session = serde_json::json!({
            "principal": "semantic-evaluation",
            "workspace_root": root,
            "scopes": ["project:cedar"]
        });
        let bytes = serde_json::to_vec(&session).map_err(|error| error.to_string())?;
        std::fs::write(&session_path, bytes).map_err(|error| error.to_string())?;
        let session =
            mneme_api::LocalSession::load(&session_path).map_err(|error| error.to_string())?;
        Ok(Harness {
            _temp: temp,
            service: mneme_api::ApiService::new(session),
        })
    }

    fn recall(
        &self,
        request_id: &str,
        query: &str,
        mode: &str,
        allow_fallback: bool,
    ) -> Result<mneme_api::CallResponse, String> {
        let payload = mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("scope"),
                mneme_core::Value::string("project:cedar"),
            ),
            (
                mneme_core::Symbol::from("query"),
                mneme_core::Value::string(query),
            ),
            (
                mneme_core::Symbol::from("at"),
                mneme_core::Value::string("1970-01-01T00:00:00.000002Z"),
            ),
            (
                mneme_core::Symbol::from("modes"),
                mneme_core::Value::sequence(vec![mneme_core::Value::symbol(mode)]),
            ),
            (
                mneme_core::Symbol::from("allow-fallback"),
                mneme_core::Value::Boolean(allow_fallback),
            ),
            (
                mneme_core::Symbol::from("max-time-ms"),
                mneme_core::Value::integer(1_000),
            ),
        ]);
        let document = mneme_core::encode_document_string(&mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("format"),
                mneme_core::Value::string(mneme_api::COMMAND_FORMAT),
            ),
            (
                mneme_core::Symbol::from("version"),
                mneme_core::Value::integer(mneme_api::COMMAND_VERSION),
            ),
            (
                mneme_core::Symbol::from("request-id"),
                mneme_core::Value::string(request_id),
            ),
            (
                mneme_core::Symbol::from("operation"),
                mneme_core::Value::symbol("recall"),
            ),
            (mneme_core::Symbol::from("payload"), payload),
        ]));
        let command = mneme_api::decode(&document).map_err(|error| error.to_string())?;
        Ok(self.service.execute(&command))
    }
}

fn project_scope() -> Result<mneme_core::ScopeId, String> {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")
        .map_err(|error| error.to_string())
}

fn member<'a>(value: &'a mneme_core::Value, name: &str) -> Result<&'a mneme_core::Value, String> {
    value
        .as_dictionary()
        .and_then(|entries| entries.get(&mneme_core::Value::symbol(name)))
        .ok_or_else(|| format!("API response is missing {name:?}"))
}

fn optional_member<'a>(value: &'a mneme_core::Value, name: &str) -> Option<&'a mneme_core::Value> {
    value
        .as_dictionary()
        .and_then(|entries| entries.get(&mneme_core::Value::symbol(name)))
}

fn symbol(value: &mneme_core::Value) -> Result<&str, String> {
    value
        .as_symbol()
        .map(|symbol| symbol.as_str())
        .ok_or_else(|| "API response member is not a symbol".to_owned())
}

fn text(value: &mneme_core::Value) -> Result<&str, String> {
    value
        .as_string()
        .ok_or_else(|| "API response member is not text".to_owned())
}

fn sequence<'a>(
    value: &'a mneme_core::Value,
    name: &str,
) -> Result<&'a [mneme_core::Value], String> {
    member(value, name)?
        .as_sequence()
        .ok_or_else(|| format!("API response member {name:?} is not a sequence"))
}

fn mode<'a>(data: &'a mneme_core::Value, wanted: &str) -> Result<&'a mneme_core::Value, String> {
    for report in sequence(data, "modes")? {
        if symbol(member(report, "mode")?)? == wanted {
            return Ok(report);
        }
    }
    Err(format!("API response omitted requested {wanted} mode"))
}

fn expectation(case: &crate::cases::Case) -> Result<&serde_json::Value, String> {
    crate::suites::datalog::expectation(case)
}

fn unavailable_without_model_claim(case: &crate::cases::Case) -> Result<(), String> {
    let expected = expectation(case)?;
    let query = crate::suites::datalog::expected_text(expected, "query", case)?;
    let expected_response =
        crate::suites::datalog::expected_text(expected, "response-status", case)?;
    let expected_execution =
        crate::suites::datalog::expected_text(expected, "execution-status", case)?;
    let expected_reason = crate::suites::datalog::expected_text(expected, "fallback-reason", case)?;
    let harness = Harness::new()?;
    let response = harness.recall(&case.id, &query, "semantic", true)?;
    if symbol(member(&response.value, "status")?)? != expected_response {
        return Err("API did not report the unavailable semantic fallback status".to_owned());
    }
    let data = member(&response.value, "data")?;
    if symbol(member(data, "execution-status")?)? != expected_execution {
        return Err(
            "API did not preserve partial execution for unavailable semantic recall".to_owned(),
        );
    }
    let semantic = mode(data, "semantic")?;
    if symbol(member(semantic, "status")?)? != "unavailable" {
        return Err("requested semantic mode was not reported unavailable".to_owned());
    }
    if optional_member(semantic, "semantic-observation").is_some() {
        return Err("unavailable semantic mode claimed a model invocation".to_owned());
    }
    let lexical = mode(data, "lexical")?;
    if symbol(member(lexical, "status")?)? != "used"
        || !text(member(lexical, "reason")?)?.contains(&expected_reason)
    {
        return Err("API did not attribute the unavailable-mode fallback to lexical".to_owned());
    }
    if !sequence(data, "candidates")?.is_empty()
        || member(data, "absence-established")?.as_boolean() != Some(false)
    {
        return Err(
            "unmatched semantic fallback produced a candidate or claimed absence".to_owned(),
        );
    }
    Ok(())
}

fn no_fallback_refuses(case: &crate::cases::Case) -> Result<(), String> {
    let expected = expectation(case)?;
    let query = crate::suites::datalog::expected_text(expected, "query", case)?;
    let expected_status = crate::suites::datalog::expected_text(expected, "api-status", case)?;
    let message_fragment = crate::suites::datalog::expected_text(expected, "error-contains", case)?;
    let harness = Harness::new()?;
    let response = harness.recall(&case.id, &query, "semantic", false)?;
    if response.ok || symbol(member(&response.value, "status")?)? != expected_status {
        return Err("API did not refuse semantic recall when fallback was disabled".to_owned());
    }
    let error = member(&response.value, "error")?;
    if symbol(member(error, "code")?)? != "unavailable"
        || !text(member(error, "message")?)?.contains(&message_fragment)
    {
        return Err("API refusal did not identify the unavailable semantic backend".to_owned());
    }
    if optional_member(&response.value, "context").is_some() {
        return Err("refused semantic request disclosed a served context".to_owned());
    }
    Ok(())
}

fn retains_lexical_only_control(
    fallback_candidates: &[mneme_core::Value],
    control_candidates: &[mneme_core::Value],
    expected_text: &str,
    expected_lexical: &str,
) -> bool {
    let control_ids = control_candidates
        .iter()
        .filter(|candidate| {
            optional_member(candidate, "text")
                .and_then(mneme_core::Value::as_string)
                .is_some_and(|candidate_text| candidate_text.contains(expected_text))
        })
        .filter_map(|candidate| {
            optional_member(candidate, "id").and_then(mneme_core::Value::as_string)
        })
        .collect::<std::collections::BTreeSet<_>>();
    fallback_candidates.iter().any(|candidate| {
        let candidate_id = optional_member(candidate, "id").and_then(mneme_core::Value::as_string);
        let origins =
            optional_member(candidate, "origins").and_then(mneme_core::Value::as_sequence);
        candidate_id.is_some_and(|id| control_ids.contains(id))
            && origins.is_some_and(|origins| {
                origins.contains(&mneme_core::Value::symbol(expected_lexical))
                    && !origins.contains(&mneme_core::Value::symbol("semantic"))
            })
    })
}

fn fallback_is_lexical_with_control(case: &crate::cases::Case) -> Result<(), String> {
    let expected = expectation(case)?;
    let query = crate::suites::datalog::expected_text(expected, "query", case)?;
    let expected_text =
        crate::suites::datalog::expected_text(expected, "candidate-text-contains", case)?;
    let expected_semantic =
        crate::suites::datalog::expected_text(expected, "semantic-status", case)?;
    let expected_lexical = crate::suites::datalog::expected_text(expected, "fallback-mode", case)?;
    let expected_response =
        crate::suites::datalog::expected_text(expected, "response-status", case)?;
    let minimum =
        crate::suites::datalog::expected_count(expected, "minimum-control-candidates", case)?;
    let harness = Harness::new()?;

    let control = harness.recall(
        &format!("{}-lexical-control", case.id),
        &query,
        "lexical",
        false,
    )?;
    let control_data = member(&control.value, "data")?;
    let control_candidates = sequence(control_data, "candidates")?;
    if control_candidates.len() < minimum
        || !control_candidates.iter().any(|candidate| {
            optional_member(candidate, "text")
                .and_then(mneme_core::Value::as_string)
                .is_some_and(|candidate_text| candidate_text.contains(&expected_text))
        })
    {
        return Err("reachable lexical control did not return its fixture source".to_owned());
    }

    let fallback = harness.recall(&case.id, &query, "semantic", true)?;
    if symbol(member(&fallback.value, "status")?)? != expected_response {
        return Err("semantic fallback did not preserve its partial response status".to_owned());
    }
    let data = member(&fallback.value, "data")?;
    let semantic = mode(data, "semantic")?;
    if symbol(member(semantic, "status")?)? != expected_semantic
        || optional_member(semantic, "semantic-observation").is_some()
    {
        return Err("missing semantic backend was presented as a model result".to_owned());
    }
    let lexical = mode(data, &expected_lexical)?;
    if symbol(member(lexical, "status")?)? != "used"
        || !text(member(lexical, "reason")?)?.contains("fallback")
    {
        return Err("fallback result was not attributed to the lexical mode".to_owned());
    }
    let fallback_candidates = sequence(data, "candidates")?;
    if !retains_lexical_only_control(
        fallback_candidates,
        control_candidates,
        &expected_text,
        &expected_lexical,
    ) {
        return Err(
            "semantic request did not return the reachable lexical control as lexical-only"
                .to_owned(),
        );
    }
    Ok(())
}

const SCENARIOS: &[crate::suites::datalog::Scenario] = &[
    crate::suites::datalog::Scenario {
        id: "semantic-unavailable-does-not-claim-model",
        expect: "unavailable-no-model-claim",
        run: unavailable_without_model_claim,
    },
    crate::suites::datalog::Scenario {
        id: "semantic-no-fallback-refuses",
        expect: "no-fallback-refusal",
        run: no_fallback_refuses,
    },
    crate::suites::datalog::Scenario {
        id: "semantic-fallback-is-lexical-with-reachable-control",
        expect: "lexical-fallback-control",
        run: fallback_is_lexical_with_control,
    },
];

/// Execute semantic unavailability/refusal/fallback cases through `mneme-api`.
pub fn execute(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    crate::suites::datalog::run_scenarios(fixtures, SUITE_ID, CAPABILITY, SCENARIOS)
}

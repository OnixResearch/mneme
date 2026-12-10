//! Versioned, device-free identity and result record for the Qwen candidate.

use std::io::Read as _;

const PROFILE_FORMAT: &str = "mneme.qwen-candidate-profiles";
const PROFILE_VERSION: u32 = 1;
const BUNDLE_ID: &str = "mneme-qwen3.8-27b-requalification/v1";
const MAX_PROFILE_BYTES: usize = 1_048_576;
const QWEN_GGUF_REPOSITORY: &str = "unsloth/Qwen3.8-27B-GGUF";
const QWEN_GGUF_REVISION: &str = "4af51b3542f775b0a8e4b310bfb3f17e01c306c9";
const QWEN_ARTIFACT: &str = "Qwen3.8-27B-UD-Q4_K_M.gguf";
const QWEN_ARTIFACT_SHA256: &str =
    "sha256:1bce504dfecd84153666928a41d8a66706f0158d3a317bc5196b72819d7dc529";
const QWEN_ARTIFACT_BYTES: u64 = 16_564_259_744;
const QWEN_CHAT_TEMPLATE_SHA256: &str =
    "sha256:12827f24b742ea4e80cdc12dbcf9622227056b9f797252a3149263d4f9aaadce";
const LLAMA_REVISION: &str = "cd959bae99ff4bed22bef2604f45241c09bbb8c8";
const LLAMA_SERVER_SHA256: &str =
    "sha256:ea37d0f4a5145fbc6d0b17241b8f852e418c9269c68088dfc09901913b63bc3a";
const CURL_SHA256: &str = "sha256:093467590bebc235471870adcbfeaaf9a3c9c06eb06f0ad5c6140073ced58acf";

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Profiles {
    format: String,
    version: u32,
    bundle_id: String,
    historical_reader_control: HistoricalControl,
    profiles: Vec<CandidateProfile>,
    bundle_digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HistoricalControl {
    profile_id: String,
    model_id: String,
    model_revision: String,
    artifact_sha256: String,
    tokenizer_id: String,
    tokenizer_sha256: String,
    runtime_id: String,
    runtime_revision: String,
    runtime_sha256: String,
    prompt_template_digest: String,
    output_schema_digest: String,
    settings_digest: String,
    decoding_settings: String,
    max_tokens: u64,
    response_format: String,
    profile_digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CandidateProfile {
    profile_id: String,
    role: String,
    model_id: String,
    model_repository: String,
    model_revision: String,
    artifact_filename: String,
    artifact_sha256: String,
    artifact_bytes: u64,
    tokenizer_id: String,
    tokenizer_repository: String,
    tokenizer_revision: String,
    tokenizer_filename: String,
    tokenizer_sha256: String,
    tokenizer_embedded_in_artifact: bool,
    chat_template_source: String,
    loaded_chat_template_sha256: String,
    runtime_repository: String,
    runtime_revision: String,
    runtime_server_sha256: String,
    runtime_architecture: String,
    runtime_argv_template: Vec<String>,
    worker_client_sha256: String,
    worker_argv_template: Vec<String>,
    prompt_template_digest: String,
    output_schema_digest: String,
    settings_digest: String,
    decoding_settings: String,
    response_format: String,
    thinking_policy: String,
    history_policy: String,
    max_input_bytes: usize,
    max_output_bytes: usize,
    max_wall_time_ms: u64,
    max_context_bytes: usize,
    max_output_tokens: u64,
    max_model_calls: usize,
    profile_digest: String,
}

/// Read the pinned, non-executable profile document and fail closed on drift.
fn load(path: &std::path::Path) -> Result<Profiles, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| {
            file.take(MAX_PROFILE_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|error| format!("cannot read Qwen profile {}: {error}", path.display()))?;
    validate_bytes(&bytes)
}

/// Parse and pin the exact candidate identity and every supported control.
fn validate_bytes(bytes: &[u8]) -> Result<Profiles, String> {
    if bytes.len() > MAX_PROFILE_BYTES {
        return Err("Qwen profile exceeds its one-MiB bound".to_owned());
    }
    let observed: Profiles = serde_json::from_slice(bytes)
        .map_err(|error| format!("invalid Qwen candidate profile: {error}"))?;
    let expected = expected_profiles()?;
    if observed != expected {
        return Err(
            "Qwen profile differs from the pinned artifact, runtime, schema, decoding, policy, or limits; assign a new profile identity"
                .to_owned(),
        );
    }
    Ok(observed)
}

/// Validate exact profile identity without exposing profile internals.
pub fn validate_candidate_profile(bytes: &[u8]) -> Result<(), String> {
    validate_bytes(bytes).map(|_| ())
}

/// Load the exact pinned profile and build its retained, non-live report.
pub fn retained_report(path: &std::path::Path) -> Result<serde_json::Value, String> {
    let profiles = load(path)?;
    Ok(report(&profiles))
}

/// Build the retained report without starting a worker or contacting a model.
fn report(profiles: &Profiles) -> serde_json::Value {
    let candidate_profiles = profiles
        .profiles
        .iter()
        .map(profile_record)
        .collect::<Vec<_>>();
    serde_json::json!({
        "format": "mneme.qwen-candidate-qualification-report",
        "version": 1,
        "bundleId": profiles.bundle_id,
        "bundleDigest": profiles.bundle_digest,
        "decision": "INCONCLUSIVE",
        "decisionReason": "no live Qwen evidence was collected",
        "taskFamily": {
            "historicalDevelopment": {"id": "cedar-correction-and-unknown", "questions": 5, "scoredQuestions": 4, "sources": 4},
            "historicalHeldOut": {"id": "birch-artifact-correction-held-out", "questions": 4, "scoredQuestions": 3, "sources": 3},
            "freshHeldOutEvidenceExists": false
        },
        "profiles": candidate_profiles,
        "runtimeSupport": {
            "backend": "ggml-org/llama.cpp",
            "revision": LLAMA_REVISION,
            "source": "common/arg.cpp:3685-3701",
            "setting": "--reasoning off sets enable_thinking=false",
            "supportEvidence": "source-verified",
            "modelBehaviorObserved": false
        },
        "historicalReaderControl": {
            "profileId": profiles.historical_reader_control.profile_id,
            "profileDigest": profiles.historical_reader_control.profile_digest,
            "modelId": profiles.historical_reader_control.model_id,
            "decodingSettings": profiles.historical_reader_control.decoding_settings,
            "maxTokens": profiles.historical_reader_control.max_tokens,
            "responseFormat": profiles.historical_reader_control.response_format
        },
        "arms": historical_arms(profiles),
        "retainedOrnithFailure": retained_ornith_failure(),
        "limitations": [
            "Source-only and deterministic results are historical Ornith-reader controls, not matched Qwen arms.",
            "The published development and held-out fixtures are historical controls; no fresh held-out family was run.",
            "No Qwen evaluation covered conflicting same-shape distractors, unrelated or revoked scopes, or unsupported claims.",
            "The pinned GGUF metadata supplies the expected loaded-template digest; no model artifact was loaded in this device-free qualification.",
            "No Qwen call, schema outcome, citation outcome, semantic-support outcome, accepted proposal, or Qwen resource cost was observed.",
            "No usefulness claim or default-behavior change is supported; deterministic consolidation remains the default."
        ],
        "freshHeldOutEvidenceExists": false,
        "usefulnessClaimed": false,
        "defaultBehaviorChanged": false
    })
}

fn profile_record(profile: &CandidateProfile) -> serde_json::Value {
    serde_json::json!({
        "profileId": profile.profile_id,
        "role": profile.role,
        "profileDigest": profile.profile_digest,
        "modelId": profile.model_id,
        "modelRepository": profile.model_repository,
        "modelRevision": profile.model_revision,
        "artifactFilename": profile.artifact_filename,
        "artifactSha256": profile.artifact_sha256,
        "artifactBytes": profile.artifact_bytes,
        "tokenizerId": profile.tokenizer_id,
        "tokenizerRepository": profile.tokenizer_repository,
        "tokenizerRevision": profile.tokenizer_revision,
        "tokenizerFilename": profile.tokenizer_filename,
        "tokenizerSha256": profile.tokenizer_sha256,
        "tokenizerEmbeddedInArtifact": profile.tokenizer_embedded_in_artifact,
        "chatTemplateSource": profile.chat_template_source,
        "loadedChatTemplateSha256": profile.loaded_chat_template_sha256,
        "runtimeRepository": profile.runtime_repository,
        "runtimeRevision": profile.runtime_revision,
        "runtimeServerSha256": profile.runtime_server_sha256,
        "runtimeArchitecture": profile.runtime_architecture,
        "runtimeArgvTemplate": profile.runtime_argv_template,
        "workerClientSha256": profile.worker_client_sha256,
        "workerArgvTemplate": profile.worker_argv_template,
        "promptTemplateDigest": profile.prompt_template_digest,
        "outputSchemaDigest": profile.output_schema_digest,
        "settingsDigest": profile.settings_digest,
        "decodingSettings": profile.decoding_settings,
        "responseFormat": profile.response_format,
        "thinkingPolicy": profile.thinking_policy,
        "historyPolicy": profile.history_policy,
        "limits": {
            "maxInputBytes": profile.max_input_bytes,
            "maxOutputBytes": profile.max_output_bytes,
            "maxWallTimeMs": profile.max_wall_time_ms,
            "maxContextBytes": profile.max_context_bytes,
            "maxOutputTokens": profile.max_output_tokens,
            "maxModelCalls": profile.max_model_calls
        }
    })
}

fn historical_arms(profiles: &Profiles) -> Vec<serde_json::Value> {
    vec![
        historical_control_arm(
            "source-only-lexical",
            "same authorized source selection, lexical retrieval, reader and citation policy as the retained comparison",
            RetainedArm::SOURCE_ONLY,
            profiles,
        ),
        historical_control_arm(
            "deterministic-consolidation",
            "same inputs and reader as source-only; deterministic pending proposals; no automatic acceptance",
            RetainedArm::DETERMINISTIC,
            profiles,
        ),
        serde_json::json!({
            "id": "qwen-model-consolidation",
            "status": "blocked",
            "reason": "live run not authorized by the owner",
            "readerProfile": profile_id(profiles, "reader"),
            "extractorProfile": profile_id(profiles, "extractor"),
            "attempts": null,
            "usage": null,
            "elapsedMicros": null,
            "schemaValidity": null,
            "citationResolution": null,
            "semanticSupport": null,
            "readerCorrectness": null,
            "downstreamAcceptance": null,
            "pendingProposalReached": false,
            "costPerAcceptedOutcome": null
        }),
    ]
}

/// One historical arm's own measurements in the retained 2026-11-14 runs
/// (`consolidation-reader-experiment{,-held-out}.json`): development first,
/// held-out second.
struct RetainedArm {
    full_elapsed_micros: [u64; 2],
    lexical_reader_elapsed_micros: [u64; 2],
    consolidation_observed_ns: [u64; 2],
    consolidation_declared_work_ms: [Option<u64>; 2],
    committed_proposals: [u64; 2],
}

impl RetainedArm {
    const SOURCE_ONLY: RetainedArm = RetainedArm {
        full_elapsed_micros: [117_127_184, 78_875_705],
        lexical_reader_elapsed_micros: [117_107_884, 78_860_051],
        consolidation_observed_ns: [0, 0],
        consolidation_declared_work_ms: [None, None],
        committed_proposals: [0, 0],
    };
    const DETERMINISTIC: RetainedArm = RetainedArm {
        full_elapsed_micros: [115_932_793, 79_012_045],
        lexical_reader_elapsed_micros: [115_895_858, 78_983_550],
        consolidation_observed_ns: [12_309_961, 9_803_568],
        consolidation_declared_work_ms: [Some(18), Some(10)],
        committed_proposals: [18, 10],
    };
}

fn historical_control_arm(
    id: &str,
    control: &str,
    arm: RetainedArm,
    profiles: &Profiles,
) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "status": "historical-reference-only",
        "readerProfile": profiles.historical_reader_control.profile_id,
        "control": control,
        "evidence": "docs/benchmarks.md#host-pinned-model-experiments-2026-11-14",
        "matchedToQwen": false,
        "development": retained_control_run(&arm, 0),
        "heldOut": retained_control_run(&arm, 1),
        "semanticSupport": null,
        "downstreamAcceptance": null,
        "costPerAcceptedOutcome": null
    })
}

fn retained_control_run(arm: &RetainedArm, split: usize) -> serde_json::Value {
    let is_held_out = split == 1;
    let (
        input_bytes,
        context_bytes,
        serialized_bytes,
        prompt_tokens,
        completion_tokens,
        total_tokens,
        metrics,
    ) = if is_held_out {
        (
            6_569,
            287,
            1_824,
            1_415,
            154,
            1_569,
            serde_json::json!({
                "questionCount": 4, "scoredQuestions": 3, "knownQuestions": 2,
                "knownCorrect": 1, "correct": 2, "incorrect": 1,
                "unknownQuestions": 1, "unknownCorrect": 1, "unscoredQuestions": 1,
                "missingQuestions": 0, "invalidCitations": 0,
                "readerAbstentions": 2, "uncertaintyReports": 2
            }),
        )
    } else {
        (
            9_767,
            934,
            3_726,
            2_163,
            191,
            2_354,
            serde_json::json!({
                "questionCount": 5, "scoredQuestions": 4, "knownQuestions": 3,
                "knownCorrect": 1, "correct": 2, "incorrect": 2,
                "unknownQuestions": 1, "unknownCorrect": 1, "unscoredQuestions": 1,
                "missingQuestions": 0, "invalidCitations": 0,
                "readerAbstentions": 1, "uncertaintyReports": 1
            }),
        )
    };
    serde_json::json!({
        "status": "complete",
        "failureCount": 0,
        "pendingProposalCount": arm.committed_proposals[split],
        "fullElapsedMicros": arm.full_elapsed_micros[split],
        "lexicalReaderElapsedMicros": arm.lexical_reader_elapsed_micros[split],
        "consolidationObservedElapsedNs": arm.consolidation_observed_ns[split],
        "consolidationDeclaredWorkMs": arm.consolidation_declared_work_ms[split],
        "readerInputBytes": input_bytes,
        "readerContextBytes": context_bytes,
        "readerContextSerializedBytes": serialized_bytes,
        "readerUsage": {
            "available": true,
            "promptTokens": prompt_tokens,
            "completionTokens": completion_tokens,
            "totalTokens": total_tokens
        },
        "extractorUsage": {"available": false, "promptTokens": null, "completionTokens": null, "totalTokens": null},
        "metrics": metrics
    })
}

fn retained_ornith_failure() -> serde_json::Value {
    serde_json::json!({
        "evidence": "docs/benchmarks.md#host-pinned-model-experiments-2026-11-14",
        "modelId": "mneme-ornith-9b-q8",
        "modelRevision": "3296bc7a404871a72ac3f1903f561459c09b5c17",
        "artifactSha256": "sha256:d0e4bebaa8b3450c62090df1408f2ee5ccb2094f9c610ffde564a654483d4f37",
        "allMalformedCalls": 28,
        "development": {"calls": 18, "tokens": 8_802, "modelElapsedMicros": 676_337_433, "parsedProposals": 0},
        "heldOut": {"calls": 10, "tokens": 4_858, "modelElapsedMicros": 347_778_225, "parsedProposals": 0},
        "modelConsolidation": {
            "development": {
                "failure": "consolidation-failed", "fullElapsedMicros": 367_565_687,
                "modelElapsedNs": 241_347_890_677_i64,
                "readerUsage": {"promptTokens": 2_163, "completionTokens": 191, "totalTokens": 2_354},
                "extractorUsage": {"promptTokens": 1_941, "completionTokens": 1_119, "totalTokens": 3_060},
                "extractorMalformedCalls": 5, "proposals": 0, "metrics": null
            },
            "heldOut": {
                "failure": "consolidation-failed", "fullElapsedMicros": 303_052_117,
                "modelElapsedNs": 220_248_681_966_i64,
                "readerUsage": {"promptTokens": 1_415, "completionTokens": 154, "totalTokens": 1_569},
                "extractorUsage": {"promptTokens": 1_575, "completionTokens": 964, "totalTokens": 2_539},
                "extractorMalformedCalls": 4, "proposals": 0, "metrics": null
            }
        },
        "costPerAcceptedOutcome": null
    })
}

fn profile_id<'a>(profiles: &'a Profiles, role: &str) -> Option<&'a str> {
    profiles
        .profiles
        .iter()
        .find(|profile| profile.role == role)
        .map(|profile| profile.profile_id.as_str())
}

fn expected_profiles() -> Result<Profiles, String> {
    let mut historical_reader_control = historical_control();
    historical_reader_control.profile_digest = historical_digest(&historical_reader_control)?;
    let mut profiles = vec![candidate_profile("reader"), candidate_profile("extractor")];
    for profile in &mut profiles {
        profile.profile_digest = candidate_digest(profile)?;
    }
    let mut expected = Profiles {
        format: PROFILE_FORMAT.to_owned(),
        version: PROFILE_VERSION,
        bundle_id: BUNDLE_ID.to_owned(),
        historical_reader_control,
        profiles,
        bundle_digest: String::new(),
    };
    expected.bundle_digest = bundle_digest(&expected)?;
    Ok(expected)
}

fn historical_control() -> HistoricalControl {
    HistoricalControl {
        profile_id: "mneme-reader-historical-control/v1".to_owned(),
        model_id: "mneme-ornith-9b-q8".to_owned(),
        model_revision: "3296bc7a404871a72ac3f1903f561459c09b5c17".to_owned(),
        artifact_sha256: "sha256:d0e4bebaa8b3450c62090df1408f2ee5ccb2094f9c610ffde564a654483d4f37"
            .to_owned(),
        tokenizer_id: "embedded-gguf-ornith-1.0-9b".to_owned(),
        tokenizer_sha256: "sha256:d0e4bebaa8b3450c62090df1408f2ee5ccb2094f9c610ffde564a654483d4f37"
            .to_owned(),
        runtime_id: "llama.cpp-cd959ba".to_owned(),
        runtime_revision: LLAMA_REVISION.to_owned(),
        runtime_sha256: LLAMA_SERVER_SHA256.to_owned(),
        prompt_template_digest: crate::reader::experiment::adapter::prompt_template_digest(),
        output_schema_digest: crate::reader::experiment::adapter::output_schema_digest(),
        settings_digest: crate::reader::experiment::adapter::settings_digest(),
        decoding_settings: crate::reader::experiment::adapter::READER_DECODING_SETTINGS.to_owned(),
        max_tokens: 256,
        response_format: "json_object".to_owned(),
        profile_digest: String::new(),
    }
}

struct RoleSettings {
    profile_id: &'static str,
    prompt_digest: String,
    schema_digest: String,
    settings_digest: String,
    decoding_settings: String,
    response_format: &'static str,
    max_output_tokens: u64,
    max_context_bytes: usize,
}

fn role_settings(role: &str) -> RoleSettings {
    if role == "reader" {
        RoleSettings {
            profile_id: "mneme-qwen3.8-27b-reader/v1",
            prompt_digest: crate::reader::experiment::adapter::prompt_template_digest(),
            schema_digest: crate::reader::experiment::adapter::output_schema_digest(),
            settings_digest: crate::reader::experiment::adapter::settings_digest(),
            decoding_settings: crate::reader::experiment::adapter::READER_DECODING_SETTINGS
                .to_owned(),
            response_format: "json_object",
            max_output_tokens: 256,
            // The reader runner's default context bound, as in the retained runs.
            max_context_bytes: 4_096,
        }
    } else {
        RoleSettings {
            profile_id: "mneme-qwen3.8-27b-extractor/v1",
            prompt_digest:
                mneme_consolidation::model_extractor::ModelExtractor::prompt_template_digest(),
            schema_digest:
                mneme_consolidation::model_extractor::ModelExtractor::output_schema_digest(),
            settings_digest: mneme_consolidation::model_extractor::ModelExtractor::settings_digest(
            ),
            // The production extractor's decoding string and grammar-constrained
            // response format; its settings digest hashes exactly this string.
            decoding_settings:
                "mneme.extractor-decoding/v2;temperature=0;top_p=1;seed=42;max_tokens=1024;grammar_constrained=true"
                    .to_owned(),
            response_format: "json_schema",
            max_output_tokens: 1_024,
            max_context_bytes: 65_536,
        }
    }
}

fn candidate_profile(role: &str) -> CandidateProfile {
    let settings = role_settings(role);
    CandidateProfile {
        profile_id: settings.profile_id.to_owned(),
        role: role.to_owned(),
        model_id: "mneme-qwen38-27b-ud-q4km-v1".to_owned(),
        model_repository: QWEN_GGUF_REPOSITORY.to_owned(),
        model_revision: QWEN_GGUF_REVISION.to_owned(),
        artifact_filename: QWEN_ARTIFACT.to_owned(),
        artifact_sha256: QWEN_ARTIFACT_SHA256.to_owned(),
        artifact_bytes: QWEN_ARTIFACT_BYTES,
        tokenizer_id: "qwen3.8-27b-gguf-embedded-tokenizer/v1".to_owned(),
        tokenizer_repository: QWEN_GGUF_REPOSITORY.to_owned(),
        tokenizer_revision: QWEN_GGUF_REVISION.to_owned(),
        tokenizer_filename: QWEN_ARTIFACT.to_owned(),
        tokenizer_sha256: QWEN_ARTIFACT_SHA256.to_owned(),
        tokenizer_embedded_in_artifact: true,
        chat_template_source: format!("{QWEN_GGUF_REPOSITORY}@{QWEN_GGUF_REVISION};GGUF chat_template metadata"),
        loaded_chat_template_sha256: QWEN_CHAT_TEMPLATE_SHA256.to_owned(),
        runtime_repository: "ggml-org/llama.cpp".to_owned(),
        runtime_revision: LLAMA_REVISION.to_owned(),
        runtime_server_sha256: LLAMA_SERVER_SHA256.to_owned(),
        runtime_architecture: "qwen35".to_owned(),
        runtime_argv_template: server_argv(),
        worker_client_sha256: CURL_SHA256.to_owned(),
        worker_argv_template: worker_argv(),
        prompt_template_digest: settings.prompt_digest,
        output_schema_digest: settings.schema_digest,
        settings_digest: settings.settings_digest,
        decoding_settings: settings.decoding_settings,
        response_format: settings.response_format.to_owned(),
        thinking_policy: "non-thinking: the pinned llama.cpp --reasoning off option sets enable_thinking=false; preserve_thinking=false; no reasoning is accepted as claim content".to_owned(),
        history_policy: "single system+user request; no assistant history; provider-private reasoning/history is not persisted".to_owned(),
        max_input_bytes: 65_536,
        max_output_bytes: 16_384,
        max_wall_time_ms: 120_000,
        max_context_bytes: settings.max_context_bytes,
        max_output_tokens: settings.max_output_tokens,
        max_model_calls: 128,
        profile_digest: String::new(),
    }
}

fn server_argv() -> Vec<String> {
    [
        "$LLAMA_SERVER",
        "--model",
        "$QWEN_MODEL_ARTIFACT",
        "--alias",
        "mneme-qwen38-27b-ud-q4km-v1",
        "--device",
        "none",
        "--n-gpu-layers",
        "0",
        "--threads",
        "4",
        "--threads-batch",
        "4",
        "--poll",
        "0",
        "--poll-batch",
        "0",
        "--ctx-size",
        "8192",
        "--batch-size",
        "1024",
        "--ubatch-size",
        "512",
        "--parallel",
        "1",
        "--cache-ram",
        "0",
        "--no-cache-prompt",
        "--no-webui",
        "--no-agent",
        "--no-slots",
        "--offline",
        "--reasoning",
        "off",
        "--predict",
        "512",
        "--seed",
        "42",
        "--temp",
        "0",
        "--top-k",
        "1",
        "--top-p",
        "1",
        "--min-p",
        "0",
        "--chat-template-kwargs",
        "{\"preserve_thinking\":false}",
        "--host",
        "127.0.0.1",
        "--port",
        "13452",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

fn worker_argv() -> Vec<String> {
    [
        "$CURL",
        "--silent",
        "--show-error",
        "--fail-with-body",
        "--max-time",
        "120",
        "--header",
        "Content-Type:application/json",
        "--data-binary",
        "@-",
        "http://127.0.0.1:13452/v1/chat/completions",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

fn historical_digest(profile: &HistoricalControl) -> Result<String, String> {
    let mut identity = profile.clone();
    identity.profile_digest.clear();
    let bytes = serde_json::to_vec(&identity)
        .map_err(|error| format!("cannot serialize historical reader identity: {error}"))?;
    Ok(mneme_recall::inference::input_digest(&bytes))
}

fn candidate_digest(profile: &CandidateProfile) -> Result<String, String> {
    let mut identity = profile.clone();
    identity.profile_digest.clear();
    let bytes = serde_json::to_vec(&identity)
        .map_err(|error| format!("cannot serialize Qwen profile identity: {error}"))?;
    Ok(mneme_recall::inference::input_digest(&bytes))
}

fn bundle_digest(profiles: &Profiles) -> Result<String, String> {
    let mut identity = profiles.clone();
    identity.bundle_digest.clear();
    let bytes = serde_json::to_vec(&identity)
        .map_err(|error| format!("cannot serialize Qwen profile bundle identity: {error}"))?;
    Ok(mneme_recall::inference::input_digest(&bytes))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const PROFILE_FIXTURE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/evaluation/evaluation/qwen38-profile.json"
    ));
    const REPORT_FIXTURE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/evaluation/evaluation/qwen38-qualification-report.json"
    ));

    struct ExtractionCase {
        fixture: mneme_consolidation::Fixture,
        input: mneme_consolidation::proposals::GeneratorInput,
        attempt: mneme_consolidation::proposals::ExtractorAttempt,
    }

    #[test]
    fn profile_fixture_binds_exact_qwen_artifact_and_supported_controls() {
        let observed = validate_bytes(PROFILE_FIXTURE.as_bytes()).expect("pinned profile");
        let expected = expected_profiles().expect("expected profile");
        assert_eq!(observed, expected);
        assert_eq!(observed.profiles.len(), 2);
        assert_eq!(observed.profiles[0].role, "reader");
        assert_eq!(observed.profiles[1].role, "extractor");
        assert_eq!(
            observed.profiles[0].profile_id,
            "mneme-qwen3.8-27b-reader/v1"
        );
        assert_eq!(observed.profiles[0].artifact_sha256, QWEN_ARTIFACT_SHA256);
        assert_eq!(
            observed.profiles[0].loaded_chat_template_sha256,
            QWEN_CHAT_TEMPLATE_SHA256
        );
        assert_eq!(
            observed.historical_reader_control.decoding_settings,
            "mneme-reader-decoding/v1;temperature=0;top_p=1;seed=42;max_tokens=256;response_format=json_object"
        );
        assert_eq!(observed.historical_reader_control.max_tokens, 256);
        assert_eq!(
            observed.historical_reader_control.response_format,
            "json_object"
        );
    }

    #[test]
    fn changed_reasoning_or_output_controls_need_a_new_profile_identity() {
        let mut profiles: Profiles = serde_json::from_str(PROFILE_FIXTURE).expect("profile JSON");
        profiles.profiles[0].thinking_policy = "thinking enabled; effort=xhigh".to_owned();
        profiles.profiles[0].profile_digest =
            candidate_digest(&profiles.profiles[0]).expect("mutated profile digest");
        profiles.bundle_digest = bundle_digest(&profiles).expect("mutated bundle digest");
        assert!(validate_bytes(&serde_json::to_vec(&profiles).expect("mutated JSON")).is_err());

        let mut profiles: Profiles = serde_json::from_str(PROFILE_FIXTURE).expect("profile JSON");
        profiles.profiles[1].response_format = "json_object".to_owned();
        profiles.profiles[1].profile_digest =
            candidate_digest(&profiles.profiles[1]).expect("mutated profile digest");
        profiles.bundle_digest = bundle_digest(&profiles).expect("mutated bundle digest");
        assert!(validate_bytes(&serde_json::to_vec(&profiles).expect("mutated JSON")).is_err());
    }

    #[test]
    fn retained_report_is_inconclusive_and_keeps_live_arm_blocked() {
        let profiles = validate_bytes(PROFILE_FIXTURE.as_bytes()).expect("pinned profile");
        let report = report(&profiles);
        assert_eq!(report["decision"], "INCONCLUSIVE");
        assert_eq!(
            report["taskFamily"]["historicalDevelopment"]["id"],
            "cedar-correction-and-unknown"
        );
        assert_eq!(
            report["taskFamily"]["historicalHeldOut"]["id"],
            "birch-artifact-correction-held-out"
        );
        assert_eq!(report["freshHeldOutEvidenceExists"], false);
        assert_eq!(
            report["runtimeSupport"]["supportEvidence"],
            "source-verified"
        );
        assert_eq!(report["runtimeSupport"]["modelBehaviorObserved"], false);
        assert_eq!(
            report["profiles"][0]["artifactSha256"],
            QWEN_ARTIFACT_SHA256
        );
        // Each historical arm reports its own retained run, not its neighbour's.
        let source_only = &report["arms"][0];
        let deterministic = &report["arms"][1];
        assert_eq!(source_only["development"]["fullElapsedMicros"], 117_127_184);
        assert_eq!(source_only["heldOut"]["fullElapsedMicros"], 78_875_705);
        assert_eq!(
            source_only["development"]["consolidationObservedElapsedNs"],
            0
        );
        assert_eq!(
            deterministic["development"]["fullElapsedMicros"],
            115_932_793
        );
        assert_eq!(deterministic["heldOut"]["fullElapsedMicros"], 79_012_045);
        assert_eq!(
            deterministic["development"]["consolidationObservedElapsedNs"],
            12_309_961
        );
        assert_eq!(
            deterministic["heldOut"]["consolidationObservedElapsedNs"],
            9_803_568
        );
        assert_eq!(deterministic["development"]["pendingProposalCount"], 18);
        assert_eq!(deterministic["heldOut"]["pendingProposalCount"], 10);
        assert_eq!(report["arms"][2]["status"], "blocked");
        assert_eq!(
            report["arms"][2]["reason"],
            "live run not authorized by the owner"
        );
        assert_eq!(
            report["arms"][2]["costPerAcceptedOutcome"],
            serde_json::Value::Null
        );
        assert_eq!(report["retainedOrnithFailure"]["allMalformedCalls"], 28);
        assert_eq!(report["usefulnessClaimed"], false);
    }

    #[test]
    fn private_expected_labels_never_enter_model_request_bytes() {
        // Run the production runner twice over the same visible fixture, once
        // with a private label changed, and compare what the worker received.
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/evaluation");
        let marker = "private-label-mutation-5a2c";
        let original = runner_requests(&root, None);
        let mutated = runner_requests(&root, Some(marker));
        assert!(
            !original.digests.is_empty(),
            "the runner invoked the reader"
        );
        assert_eq!(original.digests, mutated.digests);
        assert_eq!(original.requests, mutated.requests);
        assert!(
            mutated
                .requests
                .iter()
                .all(|request| !request.contains(marker)),
            "a private label reached the model request"
        );
    }

    struct ObservedRequests {
        digests: Vec<(String, String, Option<String>)>,
        requests: Vec<String>,
    }

    /// Run the reader experiment over the development fixture, with the first
    /// private label replaced by `label` when given, through a scripted
    /// worker that records every request it receives.
    fn runner_requests(root: &std::path::Path, label: Option<&str>) -> ObservedRequests {
        let scratch = tempfile::tempdir().expect("scratch fixtures root");
        std::fs::create_dir_all(scratch.path().join("evaluation")).expect("evaluation directory");
        std::fs::copy(
            root.join("manifest.json"),
            scratch.path().join("manifest.json"),
        )
        .expect("manifest copy");
        let mut raw: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(root.join("evaluation/reader-experiment.json"))
                .expect("fixture text"),
        )
        .expect("fixture JSON");
        if let Some(label) = label {
            raw["private"]["expectations"][0]["label"] =
                serde_json::json!({"kind": "known", "value": label});
        }
        std::fs::write(
            scratch.path().join("evaluation/reader-experiment.json"),
            serde_json::to_vec_pretty(&raw).expect("fixture bytes"),
        )
        .expect("fixture copy");
        let log = scratch.path().join("requests.log");
        let script = format!(
            "IFS= read -r request || true\nprintf '%s\\n' \"$request\" >> '{}'\nprintf '%s' '{{\"model\":\"fixture-reader\",\"choices\":[{{\"finish_reason\":\"stop\",\"message\":{{\"content\":\"{{\\\"answer\\\":null,\\\"citations\\\":[]}}\"}}}}]}}'\n",
            log.display()
        );
        let report = crate::reader::experiment::runner::run(
            scratch.path(),
            "evaluation/reader-experiment.json",
            &scripted_worker(&script),
            &crate::reader::experiment::runner::Options {
                limits: crate::reader::experiment::runner::Limits::default(),
                semantic: None,
            },
            &mneme_recall::inference::InvocationControl::new(),
        )
        .expect("scripted runner");
        let digests = report
            .arms
            .iter()
            .flat_map(|arm| {
                arm.questions.iter().map(move |question| {
                    (
                        format!("{:?}", arm.mode),
                        question.question_id.clone(),
                        question.input_digest.clone(),
                    )
                })
            })
            .collect();
        let requests = std::fs::read_to_string(&log)
            .expect("recorded requests")
            .lines()
            .map(str::to_owned)
            .collect();
        ObservedRequests { digests, requests }
    }

    /// A reader worker that runs `script` under /bin/sh with the production
    /// reader contract's digests.
    fn scripted_worker(script: &str) -> mneme_recall::inference::InvocationConfig {
        mneme_recall::inference::InvocationConfig {
            descriptor: mneme_recall::inference::ModelDescriptor {
                adapter_id: "test-scripted-worker".to_owned(),
                adapter_version: "test-only-v1".to_owned(),
                model_id: "fixture-reader".to_owned(),
                model_revision: "scripted-contract-test".to_owned(),
                artifact_digest: crate::reader::experiment::runner::digest_text(script.as_bytes()),
                tokenizer_id: "utf8-bytes-v1".to_owned(),
                tokenizer_digest: crate::reader::experiment::runner::digest_text(
                    b"fixture-reader-tokenizer",
                ),
                prompt_template_digest: crate::reader::experiment::adapter::prompt_template_digest(
                ),
                output_schema_digest: crate::reader::experiment::adapter::output_schema_digest(),
                settings_digest: crate::reader::experiment::adapter::settings_digest(),
            },
            worker: mneme_recall::inference::WorkerCommand {
                executable: std::path::PathBuf::from("/bin/sh"),
                args: vec![
                    std::ffi::OsString::from("-c"),
                    std::ffi::OsString::from(script),
                ],
            },
        }
    }

    #[test]
    fn extractor_profile_controls_match_the_production_extractor() {
        let extractor = candidate_profile("extractor");
        assert_eq!(
            mneme_recall::inference::input_digest(extractor.decoding_settings.as_bytes()),
            extractor.settings_digest,
            "the pinned decoding string and its production digest disagree"
        );
        assert_eq!(extractor.response_format, "json_schema");
        assert_eq!(extractor.max_output_tokens, 1_024);
        assert_eq!(candidate_profile("reader").max_context_bytes, 4_096);
    }

    #[test]
    fn committed_report_fixture_is_what_the_generator_produces() {
        let profiles = validate_bytes(PROFILE_FIXTURE.as_bytes()).expect("pinned profile");
        let committed: serde_json::Value =
            serde_json::from_str(REPORT_FIXTURE).expect("report fixture JSON");
        assert_eq!(committed, report(&profiles));
    }

    #[test]
    fn strict_extractor_fixtures_reject_bad_json_handles_uncertainty_and_size() {
        let valid = claim_content("entity-opaque-1", "SQLite", None);
        assert_eq!(
            run_extraction(&valid, SOURCE, 16_384).attempt.status,
            status_complete()
        );
        let fenced = format!("```json\n{valid}\n```");
        assert_eq!(
            run_extraction(&fenced, SOURCE, 16_384).attempt.status,
            status_malformed(),
            "a Markdown-fenced valid envelope is refused, never stripped"
        );
        let truncated = run_extraction(
            r#"{"schema":"mneme.extraction-contract.v1","assertions":["#,
            SOURCE,
            16_384,
        );
        assert_eq!(truncated.attempt.status, status_malformed());

        let legacy_raw_span = serde_json::json!({
            "schema": "mneme.extraction-contract.v1",
            "entities": [],
            "relations": [],
            "assertions": [{
                "item_id": "storage-engine",
                "entity_handle": "entity-opaque-1",
                "predicate": "storage-engine",
                "value": "SQLite",
                "stance": "affirm",
                "span": {"start": 23, "end": 28},
                "quote": "SQLite"
            }],
            "preferences": [],
            "procedures": []
        })
        .to_string();
        assert_eq!(
            run_extraction(&legacy_raw_span, SOURCE, 16_384)
                .attempt
                .status,
            status_malformed(),
            "raw byte spans in model output must be rejected by the quote-based contract"
        );

        let invalid_handle = claim_content("entity-not-in-roster", "SQLite", None);
        assert_eq!(
            run_extraction(&invalid_handle, SOURCE, 16_384)
                .attempt
                .status,
            status_malformed()
        );
        let empty_uncertainty = claim_content("entity-opaque-1", "SQLite", Some(""));
        assert_eq!(
            run_extraction(&empty_uncertainty, SOURCE, 16_384)
                .attempt
                .status,
            status_malformed()
        );
        let oversized_uncertainty = "u".repeat(1_025);
        let oversized = claim_content("entity-opaque-1", "SQLite", Some(&oversized_uncertainty));
        assert_eq!(
            run_extraction(&oversized, SOURCE, 16_384).attempt.status,
            status_malformed()
        );

        let large_uncertainty = "u".repeat(17_000);
        let oversized_json = claim_content("entity-opaque-1", "SQLite", Some(&large_uncertainty));
        assert_eq!(
            run_extraction(&oversized_json, SOURCE, 16_384)
                .attempt
                .status,
            status_oversized()
        );
    }

    #[test]
    fn omitted_uncertainty_is_valid_and_valid_claims_remain_pending() {
        let content = claim_content("entity-opaque-1", "SQLite", None);
        let case = run_extraction(&content, SOURCE, 16_384);
        assert_eq!(case.attempt.status, status_complete());
        let proposals = mneme_consolidation::proposals::generate_extracted_attempt(
            &case.fixture.job,
            &case.fixture.job.batch,
            &case.input,
            &case.attempt,
        )
        .expect("valid proposal reaches pending path");
        assert_eq!(proposals.len(), 1);
        assert!(matches!(
            proposals[0].disposition,
            mneme_consolidation::ProposalDisposition::Pending
        ));
        assert!(matches!(
            &proposals[0].operation,
            mneme_consolidation::ProposalOperation::Assertion(assertion)
                if assertion.uncertainty.is_none()
        ));
    }

    #[test]
    fn invalid_utf8_boundaries_and_out_of_range_spans_are_not_proposals() {
        let utf8_source = "The Cedar project uses café.";
        let valid_utf8 = claim_content("entity-opaque-1", "café", None);
        let mut split_case = run_extraction(&valid_utf8, utf8_source, 16_384);
        assert_eq!(split_case.attempt.status, status_complete());
        assert_eq!(split_case.attempt.claims.len(), 1);
        let offset =
            u64::try_from(utf8_source.find('é').expect("accented byte offset")).expect("offset");
        split_case.attempt.claims[0].span =
            mneme_core::SourceSpan::new(offset + 1, offset + 1).expect("span struct");
        assert!(
            mneme_consolidation::proposals::generate_extracted_attempt(
                &split_case.fixture.job,
                &split_case.fixture.job.batch,
                &split_case.input,
                &split_case.attempt,
            )
            .is_err()
        );

        let missing = claim_content("entity-opaque-1", "absent-quote", None);
        let missing_case = run_extraction(&missing, SOURCE, 16_384);
        assert_eq!(missing_case.attempt.status, status_complete());
        assert!(
            missing_case.attempt.claims.is_empty(),
            "ungrounded quotes never produce claims"
        );
        assert!(
            !missing_case.attempt.diagnostics.is_empty(),
            "ungrounded quotes emit a content-free pinning diagnostic"
        );

        let valid = claim_content("entity-opaque-1", "SQLite", None);
        let mut outside_case = run_extraction(&valid, SOURCE, 16_384);
        assert_eq!(outside_case.attempt.status, status_complete());
        assert_eq!(outside_case.attempt.claims.len(), 1);
        outside_case.attempt.claims[0].span =
            mneme_core::SourceSpan::new(100, 105).expect("span struct");
        assert!(
            mneme_consolidation::proposals::generate_extracted_attempt(
                &outside_case.fixture.job,
                &outside_case.fixture.job.batch,
                &outside_case.input,
                &outside_case.attempt,
            )
            .is_err()
        );
    }

    const SOURCE: &str = "The Cedar project uses SQLite.";

    fn claim_content(handle: &str, quote: &str, uncertainty: Option<&str>) -> String {
        let mut assertion = serde_json::json!({
            "item_id": "storage-engine",
            "entity_handle": handle,
            "predicate": "storage-engine",
            "value": "SQLite",
            "stance": "affirm",
            "quote": quote
        });
        if let Some(uncertainty) = uncertainty {
            assertion["uncertainty"] = serde_json::Value::String(uncertainty.to_owned());
        }
        let output = serde_json::json!({
            "schema": "mneme.extraction-contract.v1",
            "entities": [],
            "relations": [],
            "assertions": [assertion],
            "preferences": [],
            "procedures": []
        });
        output.to_string()
    }

    fn run_extraction(content: &str, source: &str, max_output_bytes: usize) -> ExtractionCase {
        let mut fixture = mneme_consolidation::fixture().expect("valid engine fixture");
        let unit = fixture
            .job
            .batch
            .units
            .iter()
            .find(|unit| unit.kind == mneme_consolidation::InputKind::SourceRevision)
            .expect("source revision unit");
        let input = mneme_consolidation::proposals::GeneratorInput::from_unit(unit, source, None);
        let entity = mneme_consolidation::proposals::EntityHandle {
            handle: "entity-opaque-1".to_owned(),
            label: "fixture source entity".to_owned(),
            record_id: mneme_core::RecordId::from_bytes([0x71; 16]),
        };
        let response = serde_json::json!({
            "model": "fixture-model",
            "choices": [{"finish_reason":"stop","message":{"content":content}}]
        })
        .to_string();
        let extractor = configured_extractor(&response, max_output_bytes);
        fixture.job.extractor = Some(extractor.extractor_descriptor().clone());
        let attempt = mneme_consolidation::proposals::Extractor::extract_attempt(
            &extractor,
            &input,
            std::slice::from_ref(&entity),
            &mneme_recall::inference::InvocationControl::new(),
        );
        ExtractionCase {
            fixture,
            input,
            attempt,
        }
    }

    fn configured_extractor(
        response: &str,
        max_output_bytes: usize,
    ) -> mneme_consolidation::model_extractor::ModelExtractor {
        let digest = |bytes: &[u8]| mneme_recall::inference::input_digest(bytes);
        let descriptor = mneme_recall::inference::ModelDescriptor {
            adapter_id: "fixture-json-worker".to_owned(),
            adapter_version: "fixture-v1".to_owned(),
            model_id: "fixture-model".to_owned(),
            model_revision: "fixture-revision".to_owned(),
            artifact_digest: digest(b"fixture-artifact"),
            tokenizer_id: "fixture-tokenizer".to_owned(),
            tokenizer_digest: digest(b"fixture-tokenizer"),
            prompt_template_digest:
                mneme_consolidation::model_extractor::ModelExtractor::prompt_template_digest(),
            output_schema_digest:
                mneme_consolidation::model_extractor::ModelExtractor::output_schema_digest(),
            settings_digest: mneme_consolidation::model_extractor::ModelExtractor::settings_digest(
            ),
        };
        let worker = mneme_recall::inference::WorkerCommand {
            executable: std::path::PathBuf::from("/bin/sh"),
            args: vec![
                std::ffi::OsString::from("-c"),
                std::ffi::OsString::from("IFS= read -r request || true; printf '%s' \"$1\""),
                std::ffi::OsString::from("sh"),
                std::ffi::OsString::from(response),
            ],
        };
        mneme_consolidation::model_extractor::ModelExtractor::new(
            mneme_recall::inference::InvocationConfig { descriptor, worker },
            mneme_recall::inference::InvocationLimits {
                max_input_bytes: 65_536,
                max_output_bytes,
                max_wall_time: std::time::Duration::from_secs(2),
            },
        )
        .expect("bounded fixture extractor")
    }

    fn status_complete() -> mneme_recall::inference::InvocationStatus {
        mneme_recall::inference::InvocationStatus::Complete
    }

    fn status_malformed() -> mneme_recall::inference::InvocationStatus {
        mneme_recall::inference::InvocationStatus::Malformed
    }

    fn status_oversized() -> mneme_recall::inference::InvocationStatus {
        mneme_recall::inference::InvocationStatus::Oversized
    }
}

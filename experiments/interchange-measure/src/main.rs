//! Default-off interchange measurement for the retained decision workspace.
//!
//! Run from this directory after reviewing the pinned revisions:
//!
//! ```sh
//! cargo run --locked --release --features measure -- --iterations 1000
//! ```
//!
//! The JSON report goes to stdout; use `--report PATH` to retain it. Nothing
//! here writes a vault, calls a store, accepts a native ADR, or changes a
//! product default. Results are recorded only after the parent actually runs
//! this command.

#![forbid(unsafe_code)]
// The live contract is compiled whole so its validation is the shipped one;
// not every contract helper is called by this measurement.
#![allow(dead_code)]

use serde::Serialize;

mod contract;
mod digest;
mod facts;
mod fixture;
mod jsonl;
mod manifest;
mod measure;
mod prose;
mod socketteer;
mod weave_arm;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FixtureReport {
    path: String,
    sha256: String,
    bytes: usize,
    canonical_json_bytes: usize,
    live_contract_validated: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AuthorityReport {
    decisions: std::collections::BTreeMap<String, String>,
    native_adrs: usize,
    forbidden_dependencies: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ArmReport {
    name: String,
    format: String,
    fixture_sha256: String,
    input_bytes: usize,
    output_bytes: usize,
    encode: measure::Stats,
    decode: measure::Stats,
    encode_deterministic: bool,
    round_trip: String,
    decoded_nodes: usize,
    decoded_items: usize,
    decoded_edges: usize,
    loss: facts::Loss,
    checks: std::collections::BTreeMap<String, bool>,
    notes: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    experiment: String,
    mode: String,
    invocation: Vec<String>,
    provenance: manifest::Provenance,
    fixture: FixtureReport,
    iterations: usize,
    warmup_iterations: usize,
    debug_assertions: bool,
    same_fixture_bytes: bool,
    latency_scope: String,
    authority: AuthorityReport,
    arms: Vec<ArmReport>,
}

struct Options {
    fixture: std::path::PathBuf,
    manifest: std::path::PathBuf,
    report: Option<std::path::PathBuf>,
    iterations: usize,
}

struct Context<'a> {
    investigation: &'a crate::contract::types::Investigation,
    canonical: &'a std::collections::BTreeSet<String>,
    prose: &'a std::collections::BTreeMap<String, String>,
    fixture_sha256: &'a str,
    input_bytes: usize,
    iterations: usize,
}

fn main() {
    match options().and_then(run) {
        Ok(()) => {}
        Err(error) => {
            // The process boundary reports a refusal; it does not panic.
            eprintln!("interchange-measure: {error}");
            std::process::exit(1);
        }
    }
}

fn options() -> Result<Options, String> {
    let crate_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut options = Options {
        fixture: crate_dir.join("fixtures/decision-workspace-investigation.json"),
        manifest: crate_dir.join("fixtures/manifest.json"),
        report: None,
        iterations: 1000,
    };
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--fixture" => {
                options.fixture = std::path::PathBuf::from(value(&mut arguments, "--fixture")?)
            }
            "--manifest" => {
                options.manifest = std::path::PathBuf::from(value(&mut arguments, "--manifest")?)
            }
            "--report" => {
                options.report = Some(std::path::PathBuf::from(value(&mut arguments, "--report")?))
            }
            "--iterations" => {
                options.iterations = value(&mut arguments, "--iterations")?
                    .parse()
                    .map_err(|error| format!("invalid iteration count: {error}"))?;
            }
            "--help" | "-h" => {
                println!("{}", usage());
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other}\n{}", usage())),
        }
    }
    Ok(options)
}

fn value(
    arguments: &mut impl Iterator<Item = String>,
    flag: &str,
) -> Result<String, String> {
    arguments
        .next()
        .ok_or_else(|| format!("{flag} needs a value"))
}

fn usage() -> &'static str {
    "cargo run --locked --release --features measure -- \
[--fixture PATH] [--manifest PATH] [--report PATH] [--iterations N]"
}

fn run(options: Options) -> Result<(), String> {
    let crate_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let repo_root = crate_dir.join("../..");
    let pinned = manifest::load(&options.manifest)?;
    let fixture_bytes = fixture::read(&options.fixture)?;
    manifest::verify(&pinned, &repo_root, &crate_dir, &fixture_bytes)?;
    let sha256 = digest::hex(&fixture_bytes);
    let investigation = fixture::parse(&fixture_bytes)?;
    let canonical = facts::canonical(&investigation)?;
    let prose = prose::all(&investigation)?;
    let context = Context {
        investigation: &investigation,
        canonical: &canonical,
        prose: &prose,
        fixture_sha256: &sha256,
        input_bytes: fixture_bytes.len(),
        iterations: options.iterations,
    };
    let arms = vec![
        jsonl_arm(&context)?,
        weave_typed_arm(&context)?,
        weave_text_arm(&context)?,
        socketteer_arm(&context)?,
    ];
    let same_fixture_bytes = arms
        .iter()
        .all(|arm| arm.fixture_sha256 == sha256);
    if !same_fixture_bytes {
        return Err("an arm measured different fixture bytes".to_owned());
    }
    let report = Report {
        experiment: "interchange-measure".to_owned(),
        mode: "measured".to_owned(),
        invocation: std::env::args().collect(),
        provenance: manifest::provenance(&pinned),
        fixture: FixtureReport {
            path: options.fixture.display().to_string(),
            sha256,
            bytes: fixture_bytes.len(),
            canonical_json_bytes: serde_json::to_vec(&investigation)
                .map_err(|error| error.to_string())?
                .len(),
            live_contract_validated: true,
        },
        iterations: options.iterations,
        warmup_iterations: measure::WARMUP,
        debug_assertions: cfg!(debug_assertions),
        same_fixture_bytes,
        latency_scope: "single in-process encode or decode of this fixture in the invoked build; not a store, Loom, or issue-17 benchmark".to_owned(),
        authority: authority(&investigation, &crate_dir)?,
        arms,
    };
    let text = serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?;
    // The stdout/report-file boundary is the only output effect.
    println!("{text}");
    if let Some(path) = &options.report {
        std::fs::write(path, format!("{text}\n"))
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    }
    Ok(())
}

fn authority(
    investigation: &crate::contract::types::Investigation,
    crate_dir: &std::path::Path,
) -> Result<AuthorityReport, String> {
    let mut decisions = std::collections::BTreeMap::new();
    for decision in &investigation.decisions {
        let kind = serde_json::to_value(&decision.kind)
            .map_err(|error| error.to_string())?
            .as_str()
            .ok_or_else(|| "decision kind did not render as a string".to_owned())?
            .to_owned();
        decisions.insert(decision.id.clone(), kind);
    }
    Ok(AuthorityReport {
        decisions,
        native_adrs: investigation.adrs.len(),
        forbidden_dependencies: manifest::forbidden_dependencies(crate_dir)?,
    })
}

fn jsonl_arm(context: &Context<'_>) -> Result<ArmReport, String> {
    let encoded = jsonl::encode(context.investigation)?;
    let decoded = jsonl::decode(&encoded)?;
    let observed = facts::canonical(&decoded)?;
    let encode = measure::timed(context.iterations, || {
        let bytes = jsonl::encode(context.investigation)?;
        Ok(bytes.len())
    })?;
    let decode = measure::timed(context.iterations, || {
        let rebuilt = jsonl::decode(&encoded)?;
        Ok(item_count(&rebuilt))
    })?;
    let again = jsonl::encode(context.investigation)?;
    Ok(ArmReport {
        name: "typed-jsonl".to_owned(),
        format: "jsonl".to_owned(),
        fixture_sha256: context.fixture_sha256.to_owned(),
        input_bytes: context.input_bytes,
        output_bytes: encoded.len(),
        encode,
        decode,
        encode_deterministic: again == encoded,
        round_trip: if &decoded == context.investigation {
            "exact".to_owned()
        } else {
            "lossy".to_owned()
        },
        decoded_nodes: item_count(&decoded),
        decoded_items: item_count(&decoded) - 1,
        decoded_edges: decoded.links.len(),
        loss: facts::compare(context.canonical, &observed),
        checks: facts::checks(&observed),
        notes: vec![
            "records keep typed relation names plus explicit parent and predecessor ids".to_owned(),
            "decode rebuilds the live contract value and revalidates it".to_owned(),
        ],
    })
}

fn weave_typed_arm(context: &Context<'_>) -> Result<ArmReport, String> {
    let encoded = weave_arm::encode_typed(context.investigation)?;
    let decoded = weave_arm::decode_typed(&encoded)?;
    let mut observed = facts::document_items(&decoded.investigation)?;
    observed.extend(facts::edge_facts(&decoded.edges));
    let encode = measure::timed(context.iterations, || {
        let bytes = weave_arm::encode_typed(context.investigation)?;
        Ok(bytes.len())
    })?;
    let decode = measure::timed(context.iterations, || {
        let rebuilt = weave_arm::decode_typed(&encoded)?;
        Ok(rebuilt.nodes)
    })?;
    let again = weave_arm::encode_typed(context.investigation)?;
    Ok(ArmReport {
        name: "independent-weave-typed-contents".to_owned(),
        format: "independent-weave".to_owned(),
        fixture_sha256: context.fixture_sha256.to_owned(),
        input_bytes: context.input_bytes,
        output_bytes: encoded.len(),
        encode,
        decode,
        encode_deterministic: again == encoded,
        round_trip: if &decoded.investigation == context.investigation {
            "exact".to_owned()
        } else {
            "lossy".to_owned()
        },
        decoded_nodes: decoded.nodes,
        decoded_items: item_count(&decoded.investigation) - 1,
        decoded_edges: decoded.edges.len(),
        loss: facts::compare(context.canonical, &observed),
        checks: facts::checks(&observed),
        notes: vec![
            "IndependentNode.from/to is one untyped edge kind; relation names and evidence pins are not stored".to_owned(),
            "contents carry each item's exact contract JSON, so payload fields survive while edge meaning does not".to_owned(),
        ],
    })
}

fn weave_text_arm(context: &Context<'_>) -> Result<ArmReport, String> {
    let encoded = weave_arm::encode_text(context.investigation, context.prose)?;
    let decoded = weave_arm::decode_text(&encoded)?;
    let mut observed = facts::prose_facts(&decoded.prose);
    observed.extend(facts::edge_facts(&decoded.edges));
    let encode = measure::timed(context.iterations, || {
        let bytes = weave_arm::encode_text(context.investigation, context.prose)?;
        Ok(bytes.len())
    })?;
    let decode = measure::timed(context.iterations, || {
        let rebuilt = weave_arm::decode_text(&encoded)?;
        Ok(rebuilt.nodes)
    })?;
    let again = weave_arm::encode_text(context.investigation, context.prose)?;
    Ok(ArmReport {
        name: "independent-weave-text-contents".to_owned(),
        format: "independent-weave".to_owned(),
        fixture_sha256: context.fixture_sha256.to_owned(),
        input_bytes: context.input_bytes,
        output_bytes: encoded.len(),
        encode,
        decode,
        encode_deterministic: again == encoded,
        round_trip: if &decoded.prose == context.prose {
            "prose-exact".to_owned()
        } else {
            "lossy".to_owned()
        },
        decoded_nodes: decoded.nodes,
        decoded_items: decoded.prose.len() - 1,
        decoded_edges: decoded.edges.len(),
        loss: facts::compare(context.canonical, &observed),
        checks: facts::checks(&observed),
        notes: vec![
            "contents carry rendered prose only; statuses, outcomes, scope, pins and relation names are absent".to_owned(),
            "the DAG still keeps multi-parent adjacency, but every edge decodes alike".to_owned(),
        ],
    })
}

fn socketteer_arm(context: &Context<'_>) -> Result<ArmReport, String> {
    let encoded = socketteer::encode(context.investigation, context.prose)?;
    let decoded = socketteer::decode(&encoded)?;
    let mut observed = facts::prose_facts(&decoded.prose);
    for (from, to) in &decoded.organization {
        observed.insert(format!("organization:{from}->{to}"));
        observed.insert(format!("linkpair:{from}->{to}"));
    }
    for id in &decoded.duplicates {
        observed.insert(format!("duplicate-id:{id}"));
    }
    let encode = measure::timed(context.iterations, || {
        let bytes = socketteer::encode(context.investigation, context.prose)?;
        Ok(bytes.len())
    })?;
    let decode = measure::timed(context.iterations, || {
        let rebuilt = socketteer::decode(&encoded)?;
        Ok(rebuilt.nodes)
    })?;
    let again = socketteer::encode(context.investigation, context.prose)?;
    Ok(ArmReport {
        name: "socketteer-nested-json".to_owned(),
        format: "socketteer-nested-json".to_owned(),
        fixture_sha256: context.fixture_sha256.to_owned(),
        input_bytes: context.input_bytes,
        output_bytes: encoded.len(),
        encode,
        decode,
        encode_deterministic: again == encoded,
        round_trip: if &decoded.prose == context.prose {
            "prose-exact".to_owned()
        } else {
            "lossy".to_owned()
        },
        decoded_nodes: decoded.nodes,
        decoded_items: decoded.prose.len() - 1,
        decoded_edges: decoded.organization.len(),
        loss: facts::compare(context.canonical, &observed),
        checks: facts::checks(&observed),
        notes: vec![
            "id/text/children keeps organizational parentage only; support, challenge and supersession have no place".to_owned(),
            "the shared assumption is duplicated under its two parents, so one identity becomes two nodes".to_owned(),
        ],
    })
}

fn item_count(investigation: &crate::contract::types::Investigation) -> usize {
    1 + investigation.alternatives.len()
        + investigation.assumptions.len()
        + investigation.attempts.len()
        + investigation.decisions.len()
        + investigation.work.len()
}

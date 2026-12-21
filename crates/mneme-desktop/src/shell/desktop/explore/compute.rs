//! Off-thread read-only workspace computations for the Explore desktop bridge.
//!
//! Every function here accepts owned inputs and returns a `Send` [`ExplorePayload`]
//! so live GUI scans run via `LoadDispatch::Background` without ever blocking
//! the Iced event loop, while `LoadDispatch::Inline` runs the exact same code
//! synchronously in unit tests and `--render-shell`.

use super::super::views::explore::dto::{
    self, CounterfactualImpact, CounterfactualView, FrontierSeverity, LivingQueryBlock,
    LivingQueryStatus, ResonanceMatch, UnboundGoldItem, VaultAtlasBadge, WeatherRevisionCell,
    display_count,
};
use mneme_desktop::model;
use std::path::{Path, PathBuf};

pub(in crate::shell::desktop) struct FrontierData {
    pub(super) revision_label: String,
    pub(super) tensions: Vec<dto::TensionHotspot>,
    pub(super) sparks: Vec<dto::BridgeSpark>,
    pub(super) unbound_gold: Vec<UnboundGoldItem>,
}

/// Owned result produced by one read-only Explore background task.
pub(in crate::shell::desktop) enum ExplorePayload {
    Resonance {
        vaults: Vec<VaultAtlasBadge>,
        target_label: String,
        result: Result<(Vec<ResonanceMatch>, u32), String>,
    },
    Frontier {
        vault_label: String,
        scope_label: String,
        result: Result<FrontierData, String>,
    },
    Weather {
        scope_label: String,
        result: Result<Vec<WeatherRevisionCell>, String>,
    },
    LivingAtlas {
        scope_label: String,
        note_title: String,
        result: Result<(String, Vec<LivingQueryBlock>), String>,
    },
    AssumeFalse(Result<CounterfactualView, String>),
    WhyNot {
        predicate: String,
        raw_terms: Vec<String>,
        result: Result<model::explore::WhyNotReport, String>,
    },
}

pub(super) fn canonical_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

pub(super) fn load_default_atlas() -> model::explore::VaultAtlas {
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    model::explore::VaultAtlas::default_path(xdg.as_deref(), home.as_deref())
        .and_then(|path| model::explore::VaultAtlas::load_optional(&path).ok())
        .unwrap_or_default()
}

pub(super) fn short_hex(text: &str) -> &str {
    text.get(..8).unwrap_or(text)
}

pub(super) fn compute_resonance_payload(
    root: PathBuf,
    scope: mneme_core::ScopeId,
    active_name: String,
    query: String,
    doc_id: Option<mneme_core::RecordId>,
) -> ExplorePayload {
    let active_canon = canonical_path(&root);
    let atlas = load_default_atlas();
    let summaries = model::explore::inspect_atlas(&atlas);
    let vaults: Vec<VaultAtlasBadge> = summaries
        .into_iter()
        .filter(|s| s.name != active_name && canonical_path(&s.path) != active_canon)
        .map(|s| VaultAtlasBadge {
            name: s.name,
            role: s.role.unwrap_or_else(|| "peer".to_owned()),
            status: match s.status {
                model::explore::VaultStatusKind::Available => dto::VaultStatus::Online,
                model::explore::VaultStatusKind::Unavailable => dto::VaultStatus::Unavailable {
                    reason: s
                        .unavailable_reason
                        .unwrap_or_else(|| "unavailable".to_owned()),
                },
            },
            document_count: u64::from(s.document_count),
            entity_count: u64::from(s.entity_count),
        })
        .collect();

    let (target_label, target) = if !query.is_empty() {
        (
            format!("query: {query}"),
            model::explore::ResonanceTarget::Query {
                text: query,
                entity_labels: Vec::new(),
                external_ids: Vec::new(),
            },
        )
    } else if let Some(doc_id) = doc_id {
        (
            format!("note {}", short_hex(&doc_id.to_hex())),
            model::explore::ResonanceTarget::Document {
                root,
                scope,
                document: doc_id,
            },
        )
    } else {
        return ExplorePayload::Resonance {
            vaults,
            target_label: String::new(),
            result: Err(
                "Enter a query or open a note to discover cross-vault resonances.".to_owned(),
            ),
        };
    };

    let req = model::explore::ResonanceRequest {
        target,
        atlas,
        scope_filter: None,
        limit: 12,
        exclude_vault_name: Some(active_name),
    };
    let result = model::explore::query_resonance(&req)
        .map(|report| {
            let matches = report
                .hits
                .into_iter()
                .map(|hit| ResonanceMatch {
                    vault: hit.vault,
                    scope: hit.scope.to_string(),
                    kind: match hit.kind {
                        model::explore::ResonanceKind::Document => dto::ResonanceKind::Document,
                        model::explore::ResonanceKind::Entity => dto::ResonanceKind::Entity,
                    },
                    record_id: hit.record_id.to_hex(),
                    path: hit.path.unwrap_or_default(),
                    title: hit.title,
                    score_percent: u8::try_from((hit.score_milli / 10).min(100)).unwrap_or(100),
                    reasons: hit.reasons,
                    shared_entities: hit.shared_entities,
                    snippet: hit.snippet,
                })
                .collect();
            (matches, report.vaults_scanned)
        })
        .map_err(|error| error.to_string());

    ExplorePayload::Resonance {
        vaults,
        target_label,
        result,
    }
}

pub(super) fn compute_frontier_payload(
    root: PathBuf,
    scope: mneme_core::ScopeId,
    active_name: String,
) -> ExplorePayload {
    let atlas = load_default_atlas();
    let scope_label = scope.to_string();
    let req = model::explore::FrontierRequest {
        root,
        scope,
        atlas: (!atlas.vaults.is_empty()).then_some(atlas),
        at: None,
        limit_per_lens: 12,
    };
    let result = model::explore::compute_frontier(&req)
        .map(|report| {
            let rev = short_hex(&report.revision.to_hex()).to_owned();
            let tensions = report
                .tension_hotspots
                .into_iter()
                .map(|t| dto::TensionHotspot {
                    record_id: t.record_id.to_hex(),
                    label: format!("{} = {}", t.predicate, t.value),
                    kind: t.lifecycle,
                    severity: match t.severity {
                        model::explore::TensionSeverity::High => FrontierSeverity::Critical,
                        model::explore::TensionSeverity::Medium => FrontierSeverity::Elevated,
                        model::explore::TensionSeverity::Low => FrontierSeverity::Opportunity,
                    },
                    independent_roots: t.corroboration_roots,
                    conflict_count: t.defeater_count,
                    detail: t.reasons.join(" · "),
                    can_assume_false: true,
                })
                .collect();
            let sparks = report
                .near_bridge_sparks
                .into_iter()
                .enumerate()
                .map(|(idx, s)| dto::BridgeSpark {
                    id: format!("spark-{idx}"),
                    label: s.label,
                    left_vault: active_name.clone(),
                    left_scope: s.local_scope.to_string(),
                    right_vault: s.peer_vault,
                    right_scope: s.peer_scope.to_string(),
                    shared_terms: vec![s.reason],
                    confidence_percent: u8::try_from((s.spark_score / 10).min(100)).unwrap_or(100),
                    severity: FrontierSeverity::Opportunity,
                })
                .collect();
            let unbound = report
                .unbound_gold
                .into_iter()
                .map(|u| UnboundGoldItem {
                    record_id: u.document_id.to_hex(),
                    title: u.title,
                    path: u.path.unwrap_or_default(),
                    word_count: u.term_count,
                    candidate_entities: display_count(u.top_terms.len()),
                    detail: u.top_terms.join(", "),
                })
                .collect();
            FrontierData {
                revision_label: rev,
                tensions,
                sparks,
                unbound_gold: unbound,
            }
        })
        .map_err(|error| error.to_string());

    ExplorePayload::Frontier {
        vault_label: active_name,
        scope_label,
        result,
    }
}

pub(super) fn compute_weather_payload(root: PathBuf, scope: mneme_core::ScopeId) -> ExplorePayload {
    let scope_label = scope.to_string();
    let req = model::explore::WeatherRequest {
        root,
        scope,
        from_sequence: None,
        to_sequence: None,
        max_steps: 48,
    };
    let result = model::explore::compute_weather_map(&req)
        .map(|map| {
            map.steps
                .into_iter()
                .map(|step| {
                    let mut highlights: Vec<String> = step
                        .triggering_documents
                        .into_iter()
                        .take(3)
                        .map(|d| d.title)
                        .collect();
                    if highlights.is_empty() && !step.ignited.is_empty() {
                        highlights.push(format!("{} ignited", step.ignited.len()));
                    }
                    WeatherRevisionCell {
                        sequence: step.sequence,
                        revision_short: short_hex(&step.revision.to_hex()).to_owned(),
                        committed_at: format_timestamp_ns(step.committed_at_ns),
                        actor: step.actor,
                        active_assertions: step.active_assertions,
                        ignited: display_count(step.ignited.len()),
                        accepted: display_count(step.promoted.len()),
                        disputed: display_count(step.disputed.len()),
                        retracted: display_count(step.retracted.len()),
                        conflict_count: step.conflict_count,
                        highlights,
                    }
                })
                .collect()
        })
        .map_err(|error| error.to_string());

    ExplorePayload::Weather {
        scope_label,
        result,
    }
}

pub(super) fn compute_living_atlas_payload(
    root: PathBuf,
    scope: mneme_core::ScopeId,
    format: mneme_notes::Format,
    source: String,
    note_title: String,
) -> ExplorePayload {
    let scope_label = scope.to_string();
    let result = model::explore::evaluate_living_preview(&root, &scope, format, &source)
        .map(|preview| {
            let revision_label = preview
                .queries
                .iter()
                .find_map(|q| q.revision.map(|r| short_hex(&r.to_hex()).to_owned()))
                .unwrap_or_else(|| "head".to_owned());
            let blocks = preview
                .queries
                .into_iter()
                .enumerate()
                .map(|(idx, q)| {
                    let rev_label = q
                        .revision
                        .map_or_else(|| "head".to_owned(), |r| short_hex(&r.to_hex()).to_owned());
                    LivingQueryBlock {
                        id: format!("q-{idx}"),
                        title: q.relation.clone(),
                        query_source: q.bundle.unwrap_or_default(),
                        columns: q.columns,
                        rows: q.sample_rows,
                        total_rows: q.row_count,
                        status: match q.status {
                            model::explore::StandingQueryStatus::Ok
                            | model::explore::StandingQueryStatus::Empty
                            | model::explore::StandingQueryStatus::Truncated => {
                                LivingQueryStatus::Live
                            }
                            model::explore::StandingQueryStatus::Pending => {
                                LivingQueryStatus::Stale { behind_revs: 0 }
                            }
                            model::explore::StandingQueryStatus::Failed => {
                                LivingQueryStatus::Error {
                                    message: q
                                        .diagnostic
                                        .unwrap_or_else(|| "query failed".to_owned()),
                                }
                            }
                        },
                        evaluated_at_revision: rev_label,
                        truncated: q.truncated,
                    }
                })
                .collect();
            (revision_label, blocks)
        })
        .map_err(|error| error.to_string());

    ExplorePayload::LivingAtlas {
        scope_label,
        note_title,
        result,
    }
}

pub(super) fn compute_assume_false_payload(
    root: PathBuf,
    scope: mneme_core::ScopeId,
    target: mneme_core::RecordId,
) -> ExplorePayload {
    let req = model::explore::AssumeFalseRequest {
        root,
        scope,
        target,
        max_ancestry_nodes: Some(256),
        max_items: 32,
    };
    let result = model::explore::assume_false(&req)
        .map(|report| CounterfactualView {
            target_id: report.target.record_id.to_hex(),
            target_label: format!("{} = {}", report.target.predicate, report.target.value),
            target_status: report.target.lifecycle,
            collapsed: report
                .collapsed_assertions
                .into_iter()
                .map(|a| CounterfactualImpact {
                    record_id: a.record_id.to_hex(),
                    label: format!("{} = {}", a.predicate, a.value),
                    kind: "assertion".to_owned(),
                    alternative_roots: 0,
                    reason: a.reason,
                })
                .collect(),
            surviving: report
                .surviving_with_alt_support
                .into_iter()
                .map(|s| {
                    let roots = display_count(s.surviving_roots.len());
                    CounterfactualImpact {
                        record_id: s.record_id.to_hex(),
                        label: format!("{} = {}", s.predicate, s.value),
                        kind: "assertion".to_owned(),
                        alternative_roots: roots,
                        reason: format!("{roots} alternative support roots remain"),
                    }
                })
                .collect(),
            affected_decisions: report
                .affected_decisions
                .into_iter()
                .map(|d| CounterfactualImpact {
                    record_id: d.record_id.to_hex(),
                    label: format!("{} ({})", d.kind, d.outcome),
                    kind: "decision".to_owned(),
                    alternative_roots: 0,
                    reason: d.rationale,
                })
                .collect(),
            contraction_summary: format!(
                "Hansson kernel contraction: {} incised, {} derivations invalidated",
                report.kernel_plan.incised_premises.len(),
                report.kernel_plan.invalidated_derivations.len()
            ),
            is_computing: false,
        })
        .map_err(|error| error.to_string());

    ExplorePayload::AssumeFalse(result)
}

pub(super) fn compute_why_not_payload(
    root: PathBuf,
    scope: mneme_core::ScopeId,
    predicate: String,
    raw_terms: Vec<String>,
) -> ExplorePayload {
    let terms: Vec<mneme_core::Value> = raw_terms
        .iter()
        .map(|t| {
            if let Some(sym) = t.strip_prefix(':') {
                mneme_core::Value::symbol(sym)
            } else {
                mneme_core::Value::string(t.as_str())
            }
        })
        .collect();
    let req = model::explore::WhyNotRequest {
        root,
        scope,
        actor: "explore-why-not".to_owned(),
        revision: None,
        bundle: default_epistemic_why_not_bundle(),
        predicate: predicate.clone(),
        terms,
        max_work: 50_000,
        max_depth: 12,
        max_reasons: 24,
    };
    let result = model::explore::explain_why_not(&req).map_err(|error| error.to_string());
    ExplorePayload::WhyNot {
        predicate,
        raw_terms,
        result,
    }
}

fn default_epistemic_why_not_bundle() -> mneme_datalog::RuleBundle {
    use mneme_datalog::{Atom, Literal, Rule, RuleBundle, RuleBundleOptions, Term};
    RuleBundle::new(RuleBundleOptions {
        id: "explore.epistemic-default".to_owned(),
        version: "1".to_owned(),
        schema_version: 2,
        base_predicates: std::collections::BTreeMap::from([
            ("entity".to_owned(), 3),
            ("assertion".to_owned(), 4),
            ("denial".to_owned(), 4),
            ("relation".to_owned(), 4),
        ]),
        complete_predicates: std::collections::BTreeSet::new(),
        rules: vec![
            Rule {
                id: "r.known-entity".to_owned(),
                head: Atom {
                    predicate: "known_entity".to_owned(),
                    terms: vec![Term::var("id"), Term::var("label")],
                },
                body: vec![Literal::Positive(Atom {
                    predicate: "entity".to_owned(),
                    terms: vec![Term::var("id"), Term::var("_kind"), Term::var("label")],
                })],
                actions: Vec::new(),
                lattice_merge: None,
            },
            Rule {
                id: "r.denied-claim".to_owned(),
                head: Atom {
                    predicate: "denied_claim".to_owned(),
                    terms: vec![Term::var("s"), Term::var("p"), Term::var("v")],
                },
                body: vec![Literal::Positive(Atom {
                    predicate: "denial".to_owned(),
                    terms: vec![
                        Term::var("s"),
                        Term::var("p"),
                        Term::var("v"),
                        Term::var("_d"),
                    ],
                })],
                actions: Vec::new(),
                lattice_merge: None,
            },
            Rule {
                id: "r.undefeated-belief".to_owned(),
                head: Atom {
                    predicate: "undefeated_belief".to_owned(),
                    terms: vec![Term::var("s"), Term::var("p"), Term::var("v")],
                },
                body: vec![
                    Literal::Positive(Atom {
                        predicate: "assertion".to_owned(),
                        terms: vec![
                            Term::var("s"),
                            Term::var("p"),
                            Term::var("v"),
                            Term::var("_a"),
                        ],
                    }),
                    Literal::Negative(Atom {
                        predicate: "denied_claim".to_owned(),
                        terms: vec![Term::var("s"), Term::var("p"), Term::var("v")],
                    }),
                ],
                actions: Vec::new(),
                lattice_merge: None,
            },
            Rule {
                id: "r.open-conflict".to_owned(),
                head: Atom {
                    predicate: "open_conflict".to_owned(),
                    terms: vec![Term::var("s"), Term::var("p"), Term::var("v")],
                },
                body: vec![
                    Literal::Positive(Atom {
                        predicate: "assertion".to_owned(),
                        terms: vec![
                            Term::var("s"),
                            Term::var("p"),
                            Term::var("v"),
                            Term::var("_a"),
                        ],
                    }),
                    Literal::Positive(Atom {
                        predicate: "denial".to_owned(),
                        terms: vec![
                            Term::var("s"),
                            Term::var("p"),
                            Term::var("v"),
                            Term::var("_d"),
                        ],
                    }),
                ],
                actions: Vec::new(),
                lattice_merge: None,
            },
        ],
    })
}

pub(super) fn format_timestamp_ns(ns: i64) -> String {
    if ns <= 0 {
        return "epoch".to_owned();
    }
    let secs = ns / 1_000_000_000;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    // Howard Hinnant's civil-from-days algorithm (UTC).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

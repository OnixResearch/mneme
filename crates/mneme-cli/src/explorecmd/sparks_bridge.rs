//! Cairn proposal emission and literature<->architecture code-vault resonance helpers for [`super::sparks`].

use std::collections::BTreeMap;
use std::path::Path;

use super::ExploreError;
use super::frontier::{NearBridgeSpark, SparkEndpoint};
use super::sparks::SparkTriageEntry;

/// Emit a draft Cairn change directory (`proposal.md` + `tasks.md`) from an accepted spark.
pub(super) fn emit_cairn_change_proposal(
    changes_root: &Path,
    entry: &SparkTriageEntry,
) -> Result<String, ExploreError> {
    let change_slug = format!("spark-{}", entry.spark_id.replace('_', "-"));
    let change_dir = changes_root.join(&change_slug);
    std::fs::create_dir_all(&change_dir).map_err(|err| {
        ExploreError::Message(format!(
            "cannot create cairn change dir {}: {err}",
            change_dir.display()
        ))
    })?;
    let note = entry
        .note
        .as_deref()
        .unwrap_or("Accepted via spark triage.");
    let proposal = format!(
        "# Change: {change_slug}\n\n\
         - **Spark ID:** `{}`\n\
         - **Kind:** `{}`\n\
         - **Bridge Key:** `{}`\n\
         - **Left Endpoint:** `{}` ({}/{})\n\
         - **Right Endpoint:** `{}` ({}/{})\n\n\
         ## Why\n\n\
         {note}\n\n\
         ## What Changes\n\n\
         - Materialize and verify the bridge between `{}` and `{}`.\n\
         - Add regression tests and update `docs/architecture.mneme` if boundaries shift.\n",
        entry.spark_id,
        entry.kind,
        entry.bridge_key,
        entry.left_label,
        entry.left_vault,
        entry.left_scope,
        entry.right_label,
        entry.right_vault,
        entry.right_scope,
        entry.left_label,
        entry.right_label,
    );
    let tasks = format!(
        "# Tasks: {change_slug}\n\n\
         - [ ] Inspect endpoints `{}` and `{}`\n\
         - [ ] Claim narrow Kiln unit(s) for affected repo path(s)\n\
         - [ ] Implement upstream change + regression test\n\
         - [ ] Run `cairn validate --mneme-check` and merge to `main`\n",
        entry.left_label, entry.right_label,
    );
    std::fs::write(change_dir.join("proposal.md"), proposal)
        .map_err(|err| ExploreError::Message(format!("cannot write proposal.md: {err}")))?;
    std::fs::write(change_dir.join("tasks.md"), tasks)
        .map_err(|err| ExploreError::Message(format!("cannot write tasks.md: {err}")))?;
    Ok(change_dir.display().to_string())
}

type CodeTermIndex = BTreeMap<String, Vec<(String, String, String)>>;

fn build_code_term_index(code_ws: &mneme_store::Workspace) -> CodeTermIndex {
    let mut index: CodeTermIndex = BTreeMap::new();
    for etype in ["struct", "trait", "module", "file"] {
        let query = mneme_store::EntityQuery {
            scope: None,
            entity_type: Some(etype.to_owned()),
            external_id: None,
            after: None,
            limit: Some(512),
        };
        let Ok(page) = code_ws.query_entities(&query) else {
            continue;
        };
        for item in page.items {
            for token in arch_tokens(&item.label) {
                let bucket = index.entry(token).or_default();
                if bucket.len() < 4 {
                    bucket.push((
                        item.scope.to_string(),
                        item.record_id.to_hex(),
                        item.label.clone(),
                    ));
                }
            }
        }
    }
    index
}

fn best_code_match(
    doc_title: &str,
    code_terms: &CodeTermIndex,
) -> Option<(usize, String, String, String, String)> {
    let mut hits: BTreeMap<(String, String, String), Vec<String>> = BTreeMap::new();
    for tok in arch_tokens(doc_title) {
        if let Some(matches) = code_terms.get(&tok) {
            for m in matches {
                hits.entry(m.clone()).or_default().push(tok.clone());
            }
        }
    }
    let mut best: Option<(usize, String, String, String, String)> = None;
    for ((c_scope, c_id, c_label), mut matched) in hits {
        matched.sort();
        matched.dedup();
        if matched.len() >= 2 && best.as_ref().is_none_or(|(cnt, ..)| matched.len() > *cnt) {
            best = Some((matched.len(), matched.join("+"), c_scope, c_id, c_label));
        }
    }
    best
}

/// Match research documents in `primary_root` against indexed symbols in `code_vault`
/// using strictly bounded SQLite metadata queries (never full workspace snapshots).
pub(super) fn collect_architecture_resonance_sparks(
    primary_root: &Path,
    code_vault: &Path,
    limit: usize,
) -> Vec<NearBridgeSpark> {
    let (Ok(primary_ws), Ok(code_ws)) = (
        super::open_read_only(primary_root),
        super::open_read_only(code_vault),
    ) else {
        return Vec::new();
    };
    let Ok(docs) = super::query_documents_bounded(&primary_ws, None, 512) else {
        return Vec::new();
    };
    let code_terms = build_code_term_index(&code_ws);
    let primary_name = vault_display_name(primary_root, "primary");
    let code_name = vault_display_name(code_vault, "code-vault");
    let mut out = Vec::new();
    for doc in docs {
        let Some((cnt, key, c_scope, c_id, c_label)) = best_code_match(&doc.title, &code_terms)
        else {
            continue;
        };
        out.push(NearBridgeSpark {
            kind: "architecture_resonance",
            bridge_key: key.clone(),
            score: ((4.4 + (cnt as f64 * 0.45).min(1.8)) * 10_000.0).round() / 10_000.0,
            left: SparkEndpoint {
                vault: primary_name.clone(),
                scope: doc.scope.to_string(),
                record_id: doc.record_id.to_hex(),
                label: doc.title.clone(),
            },
            right: SparkEndpoint {
                vault: code_name.clone(),
                scope: c_scope,
                record_id: c_id,
                label: c_label,
            },
            reason: format!("research document resonates with fleet code symbol on [{key}]"),
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}

fn vault_display_name(path: &Path, fallback: &str) -> String {
    path.file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
        .to_owned()
}

pub(super) fn arch_tokens(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                cur.push(lc);
            }
        } else if !cur.is_empty() {
            push_if_salient(&mut out, std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        push_if_salient(&mut out, cur);
    }
    out.sort();
    out.dedup();
    out
}

fn push_if_salient(out: &mut Vec<String>, token: String) {
    if token.len() >= 5
        && !matches!(
            token.as_str(),
            "tests" | "index" | "utils" | "types" | "error" | "build" | "state" | "async"
        )
    {
        out.push(token);
    }
}

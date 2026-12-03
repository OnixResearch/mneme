//! Acceptance suite for JSON Canvas 1.0 interchange, real folder-vault rename
//! tracking, saved documents and spatial hit testing.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RoundTripExpectation {
    document: serde_json::Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SavedExpectation {
    node_types: Vec<String>,
    node_count: usize,
    edge_count: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RenameExpectation {
    title: String,
    new_path: String,
    canvas_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GeometryExpectation {
    document: serde_json::Value,
    point: (f64, f64),
    hit: Option<String>,
    anchors: Vec<(f64, f64)>,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "obsidian-round-trip-keeps-unknown-fields" => round_trip_case(case),
        "mneme-save-is-json-canvas" => saved_case(case),
        "folder-rename-rewrites-file-card" => rename_case(case),
        "geometry-hit-test-and-edge-anchors" => geometry_case(case),
        other => Err(format!("unknown Canvas acceptance case {other}")),
    }
}

fn empty_document() -> mneme_desktop::model::canvas::Document {
    mneme_desktop::model::canvas::Document {
        nodes: Vec::new(),
        edges: Vec::new(),
        extra: std::collections::BTreeMap::new(),
    }
}

/// JSON Canvas interchange and spatial file behavior over production code.
pub fn run(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/canvas", "canvas", run_case)
}

fn round_trip_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: RoundTripExpectation = super::ui::decode(case)?;
    let source = serde_json::to_vec(&expected.document).map_err(|error| error.to_string())?;
    let document = mneme_desktop::model::canvas::Document::parse(&source)?;
    let saved = document.to_json()?;
    let actual: serde_json::Value =
        serde_json::from_slice(&saved).map_err(|error| error.to_string())?;
    if actual != expected.document {
        return Err("JSON Canvas round trip changed an unknown field or node kind".to_owned());
    }
    Ok(())
}

fn saved_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: SavedExpectation = super::ui::decode(case)?;
    let mut document = empty_document();
    document.add_file("Alpha.md")?;
    let text = document.add_text()?;
    let group = document.add_group()?;
    document.connect(
        &text,
        mneme_desktop::model::canvas::Side::Right,
        &group,
        mneme_desktop::model::canvas::Side::Left,
    )?;
    let saved = document.to_json()?;
    let reopened = mneme_desktop::model::canvas::Document::parse(&saved)?;
    let node_types: Vec<String> = reopened
        .nodes
        .iter()
        .map(|node| node.kind.clone())
        .collect();
    if node_types != expected.node_types
        || reopened.nodes.len() != expected.node_count
        || reopened.edges.len() != expected.edge_count
    {
        return Err(format!(
            "saved JSON Canvas has {} node types {node_types:?} and {} edges",
            reopened.nodes.len(),
            reopened.edges.len()
        ));
    }
    Ok(())
}

fn rename_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: RenameExpectation = super::ui::decode(case)?;
    let folder = tempfile::tempdir().map_err(|error| error.to_string())?;
    let (vault, document_id) = seed_rename_member(folder.path())?;
    seed_member_reference(&vault, folder.path(), document_id, &expected.canvas_path)?;
    let change = vault
        .rename_note(
            document_id,
            mneme_desktop::notes::creation::RenameRequest {
                title: &expected.title,
                path: &expected.new_path,
            },
        )
        .map_err(|error| error.to_string())?;
    verify_member_path(folder.path(), &expected, &change.path)
}

fn seed_rename_member(
    folder: &std::path::Path,
) -> Result<(mneme_desktop::notes::Vault, mneme_core::RecordId), String> {
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "canvas")
        .map_err(|error| error.to_string())?;
    let vault = mneme_desktop::notes::Vault::ensure_folder(folder, "canvas-suite", scope)
        .map_err(|error| error.to_string())?;
    let document_id = vault
        .create_note("Original", mneme_notes::Format::Markdown)
        .map_err(|error| error.to_string())?;
    Ok((vault, document_id))
}

fn seed_member_reference(
    vault: &mneme_desktop::notes::Vault,
    folder: &std::path::Path,
    document_id: mneme_core::RecordId,
    canvas_path: &str,
) -> Result<(), String> {
    let old_path = vault
        .index()
        .map_err(|error| error.to_string())?
        .notes()
        .find(|note| note.document == document_id)
        .map(|note| note.path.clone())
        .ok_or_else(|| "created note is absent from the folder index".to_owned())?;
    let mut document = empty_document();
    document.add_file(&old_path)?;
    mneme_desktop::model::canvas::Store::create(folder, canvas_path, &document)?;
    Ok(())
}

fn verify_member_path(
    folder: &std::path::Path,
    expected: &RenameExpectation,
    actual_path: &str,
) -> Result<(), String> {
    let saved = mneme_desktop::model::canvas::Store::read(folder, &expected.canvas_path)?;
    if actual_path != expected.new_path
        || saved.nodes.first().and_then(|node| node.file.as_deref())
            != Some(expected.new_path.as_str())
    {
        return Err(format!(
            "rename ended at {:?}, canvas path is {:?}",
            actual_path,
            saved.nodes.first().and_then(|node| node.file.as_deref())
        ));
    }
    Ok(())
}

fn geometry_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: GeometryExpectation = super::ui::decode(case)?;
    let source = serde_json::to_vec(&expected.document).map_err(|error| error.to_string())?;
    let document = mneme_desktop::model::canvas::Document::parse(&source)?;
    let point = mneme_desktop::model::canvas::Point {
        x: expected.point.0,
        y: expected.point.1,
    };
    if document.hit_test(point) != expected.hit.as_deref() {
        return Err(format!("hit test returned {:?}", document.hit_test(point)));
    }
    let edge = document
        .edges
        .first()
        .ok_or_else(|| "geometry fixture has no edge".to_owned())?;
    let actual = document
        .edge_anchors(edge)
        .ok_or_else(|| "geometry edge has a missing node".to_owned())?;
    let actual = [(actual.0.x, actual.0.y), (actual.1.x, actual.1.y)];
    if expected.anchors.len() != 2
        || actual
            .iter()
            .zip(&expected.anchors)
            .any(|(actual, expected)| {
                (actual.0 - expected.0).abs() > 0.001 || (actual.1 - expected.1).abs() > 0.001
            })
    {
        return Err(format!("edge anchors are {actual:?}"));
    }
    Ok(())
}

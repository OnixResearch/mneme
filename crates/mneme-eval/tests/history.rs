//! Synthetic history fixture loading and determinism.
#![allow(clippy::expect_used)]

use std::path::PathBuf;

use mneme_eval::{ExpectedLabel, load_history};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/evaluation/histories")
        .join(name)
}

#[test]
fn histories_load_deterministically_with_exact_bytes_and_labels() {
    let first = load_history(&fixture("project-history.json")).expect("history");
    let second = load_history(&fixture("project-history.json")).expect("history");
    assert_eq!(first, second);
    assert_eq!(first.events[0].id, "event-01");
    assert_eq!(first.events[1].id, "event-02");
    assert_eq!(first.expected_claims[0].id, "claim-storage");
    assert!(matches!(
        first.expected_claims[0].label,
        ExpectedLabel::Known { .. }
    ));
    assert!(matches!(
        first.expected_claims[1].label,
        ExpectedLabel::Unknown { .. }
    ));
    assert!(matches!(
        first.expected_claims[2].label,
        ExpectedLabel::Unscored { .. }
    ));
    assert_eq!(first.scope, "project:cedar");

    let other = load_history(&fixture("cross-scope-history.json")).expect("other history");
    assert_eq!(other.scope, "project:birch");
    assert_ne!(other.history_id, first.history_id);
    assert_eq!(other.events[0].source_digest, first.events[0].source_digest);
}

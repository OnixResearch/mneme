//! Synthetic history fixture loading and determinism.
#![allow(clippy::expect_used)]

fn fixture(name: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/evaluation/histories")
        .join(name)
}

#[test]
fn histories_load_deterministically_with_exact_bytes_and_labels() {
    let first = mneme_eval::entry::load_history(&fixture("project-history.json")).expect("history");
    let second =
        mneme_eval::entry::load_history(&fixture("project-history.json")).expect("history");
    assert_eq!(first, second);
    assert_eq!(first.events[0].id, "event-01");
    assert_eq!(first.events[1].id, "event-02");
    assert_eq!(first.expected_claims[0].id, "claim-storage");
    assert!(matches!(
        first.expected_claims[0].label,
        mneme_eval::entry::ExpectedLabel::Known { .. }
    ));
    assert!(matches!(
        first.expected_claims[1].label,
        mneme_eval::entry::ExpectedLabel::Unknown { .. }
    ));
    assert!(matches!(
        first.expected_claims[2].label,
        mneme_eval::entry::ExpectedLabel::Unscored { .. }
    ));
    assert_eq!(first.scope, "project:cedar");

    let other = mneme_eval::entry::load_history(&fixture("cross-scope-history.json"))
        .expect("other history");
    assert_eq!(other.scope, "project:birch");
    assert_ne!(other.history_id, first.history_id);
    assert_eq!(other.events[0].source_digest, first.events[0].source_digest);
}

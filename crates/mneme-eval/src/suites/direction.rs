//! Model-free product invariants over real engine revisions and the shared
//! direction service. No fixture outcome is a campaign, model or UI proof.

mod local;
mod scenarios;
mod space;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    objective: String,
    problem: String,
}

/// Exercise application context using deterministic synthetic records only.
pub fn execute(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(
        fixtures,
        "direction/context",
        "project-direction-context",
        run_case,
    )
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    let input: Input = super::ui::decode(case)?;
    match case.id.as_str() {
        "history-binding-conflict-and-retry" => scenarios::history(&input),
        "separate-freshness-axes" => scenarios::freshness(&input),
        "unknown-outcome-inspection-is-read-only" => scenarios::unknown(&input),
        "exposure-correction-truncation-and-cached-access" => scenarios::exposure(&input),
        "independent-support-survives-withdrawal" => scenarios::independent(&input),
        "human-answers-apply-only-in-their-valid-scope" => scenarios::answers(&input),
        "research-projection-cannot-bypass-current-inputs" => scenarios::research(&input),
        "declared-local-context-preserves-classes-and-optional-absence" => local::context(&input),
        other => Err(format!("unknown direction context case {other}")),
    }
}

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn require(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

fn id(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}
fn revision(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn native(owner: &str, id: &str, revision: &str) -> mneme_notes::direction::NativeRef {
    mneme_notes::direction::NativeRef {
        owner: owner.to_owned(),
        id: id.to_owned(),
        revision: revision.to_owned(),
        digest: mneme_core::ContentDigest::of_source_bytes(revision.as_bytes()).to_hex(),
    }
}

fn subject() -> mneme_notes::direction::Subject {
    mneme_notes::direction::Subject {
        candidate: native("candidate-verifier", "candidate", "tree-a"),
        policy: native("candidate-verifier", "policy", "policy-a"),
        verifier: native("candidate-verifier", "profile", "profile-a"),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn context_contract_cases() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/evaluation/direction/context.json");
        let cases = crate::suites::load_cases(&path, "direction/context");
        assert!(cases.is_ok(), "{cases:?}");
        for case in cases.into_iter().flatten() {
            let result = crate::suites::declared_expectation(&case, &case.id)
                .and_then(|()| super::run_case(&case));
            assert!(result.is_ok(), "{}: {result:?}", case.id);
        }
    }
}

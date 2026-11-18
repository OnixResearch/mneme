use super::*;

/// The exact synthetic owner projection every declared context case writes.
const POLICY: &str = "Captured generated owner constraint; Mneme does not enforce it";

pub(super) fn context(input: &Input) -> Result<(), String> {
    let first = tempfile::tempdir().map_err(err)?;
    let second = tempfile::tempdir().map_err(err)?;
    declared_files(input, [first.path(), second.path()])?;
    let mut request = declared_request(input);
    let local = mneme_desktop::model::direction::cairn::inspect(first.path(), None, &request)?;
    let relocated = mneme_desktop::model::direction::cairn::inspect(second.path(), None, &request)?;
    require_identity(&local, &relocated)?;
    require_authority_order(&local)?;
    require_owner_pin(&local)?;
    require_optional_absence(&local)?;
    require_portable_admission(&local)?;
    require_declared_paths(first.path(), &mut request)?;
    require_changed_projection(first.path(), &mut request)?;
    require_symlink_isolation(first.path(), second.path(), &mut request)
}

fn declared_files(input: &Input, roots: [&std::path::Path; 2]) -> Result<(), String> {
    for root in roots {
        std::fs::write(root.join("fact.txt"), &input.objective).map_err(err)?;
        std::fs::write(root.join("policy.txt"), POLICY).map_err(err)?;
    }
    Ok(())
}

fn declared_request(input: &Input) -> mneme_desktop::model::direction::cairn::Request {
    mneme_desktop::model::direction::cairn::Request {
        version: 1,
        policy_identity: "synthetic-owner-policy-v1".to_owned(),
        project_identity: "cedar".to_owned(),
        files: vec![
            mneme_desktop::model::direction::cairn::FileRef {
                id: "fact".to_owned(),
                source_root: mneme_desktop::model::direction::cairn::Root::Project,
                path: "fact.txt".to_owned(),
                required: true,
                priority: 20,
            },
            mneme_desktop::model::direction::cairn::FileRef {
                id: "optional".to_owned(),
                source_root: mneme_desktop::model::direction::cairn::Root::Lifecycle,
                path: "optional.txt".to_owned(),
                required: false,
                priority: 30,
            },
        ],
        guidance: vec![mneme_desktop::model::direction::cairn::Guidance {
            id: "guidance".to_owned(),
            text: input.problem.clone(),
            priority: 0,
        }],
        owner_projections: vec![mneme_desktop::model::direction::cairn::OwnerProjection {
            id: "captured-native-context".to_owned(),
            source_root: mneme_desktop::model::direction::cairn::Root::Project,
            path: "policy.txt".to_owned(),
            expected_digest: mneme_core::ContentDigest::of_source_bytes(POLICY.as_bytes()).to_hex(),
            owner: native("cairn", "ADR-001", "native-state-r1"),
            authority: mneme_notes::direction::selection::Authority::PolicyConstraint,
            priority: 0,
        }],
    }
}

fn require_identity(
    first: &mneme_desktop::model::direction::cairn::Result,
    second: &mneme_desktop::model::direction::cairn::Result,
) -> Result<(), String> {
    require(
        first.valid && first.portable_identity == second.portable_identity,
        "optional absence blocked context or checkout path changed portable identity",
    )
}

fn require_authority_order(
    inspected: &mneme_desktop::model::direction::cairn::Result,
) -> Result<(), String> {
    require(
        inspected
            .entries
            .iter()
            .map(|entry| entry.authority)
            .collect::<Vec<_>>()
            == vec![
                mneme_notes::direction::selection::Authority::PolicyConstraint,
                mneme_notes::direction::selection::Authority::ProjectFact,
                mneme_notes::direction::selection::Authority::ProjectFact,
                mneme_notes::direction::selection::Authority::AdvisoryGuidance,
            ],
        "native policy, project facts and advisory guidance were collapsed or reordered",
    )
}

fn require_owner_pin(
    inspected: &mneme_desktop::model::direction::cairn::Result,
) -> Result<(), String> {
    let owner = inspected
        .entries
        .first()
        .ok_or("native projection missing")?;
    require(
        owner
            .owner
            .as_ref()
            .is_some_and(|owner| owner.id == "ADR-001" && owner.revision == "native-state-r1")
            && inspected.entries.iter().all(|entry| !entry.enforced_here),
        "native ADR identity became local enforcement or was discarded",
    )
}

fn require_optional_absence(
    inspected: &mneme_desktop::model::direction::cairn::Result,
) -> Result<(), String> {
    let absent = inspected
        .entries
        .iter()
        .find(|entry| entry.id == "optional")
        .ok_or("optional absence was omitted")?;
    require(
        absent.text.is_none() && !absent.required && absent.status.starts_with("unavailable"),
        "optional absence was filled or hidden",
    )
}

fn require_portable_admission(
    inspected: &mneme_desktop::model::direction::cairn::Result,
) -> Result<(), String> {
    let portable = serde_json::to_value(&inspected.portable).map_err(err)?;
    require(
        portable.as_array().is_some_and(|entries| {
            entries
                .iter()
                .all(|entry| entry.get("text").is_none() && entry.get("absolute_path").is_none())
        }),
        "portable context exported raw text or an absolute checkout path",
    )?;
    let mut forged = portable
        .as_array()
        .and_then(|entries| entries.first())
        .cloned()
        .ok_or("portable entry missing")?;
    forged
        .as_object_mut()
        .ok_or("portable entry is not an object")?
        .insert("text".to_owned(), serde_json::json!("not portable"));
    require(
        serde_json::from_value::<mneme_desktop::model::direction::cairn::PortableEntry>(forged)
            .is_err(),
        "portable admission accepted raw text",
    )?;
    require(serde_json::from_value::<mneme_desktop::model::direction::cairn::FileRef>(serde_json::json!({"id":"bad","source_root":"project","path":"fact.txt", "required":true,
        "priority":0,"authority":"policy_constraint"})).is_err(), "project file declaration forged a generated policy class")
}

fn require_declared_paths(
    root: &std::path::Path,
    request: &mut mneme_desktop::model::direction::cairn::Request,
) -> Result<(), String> {
    request.files[1].required = true;
    require(
        !mneme_desktop::model::direction::cairn::inspect(root, None, request)?.valid,
        "required absence became nonblocking",
    )?;
    request.files[1].required = false;
    for path in [
        "https://example.invalid/context",
        "../fact.txt",
        "/fact.txt",
        "a/./fact.txt",
        "a//fact.txt",
        "*.txt",
        "$HOME/fact.txt",
    ] {
        request.files[0].path = path.to_owned();
        require(
            mneme_desktop::model::direction::cairn::inspect(root, None, request).is_err(),
            "unsupported context input was read or silently omitted",
        )?;
    }
    request.files[0].path = "fact.txt".to_owned();
    Ok(())
}

fn require_changed_projection(
    root: &std::path::Path,
    request: &mut mneme_desktop::model::direction::cairn::Request,
) -> Result<(), String> {
    std::fs::write(root.join("policy.txt"), "changed owner projection").map_err(err)?;
    require(
        !mneme_desktop::model::direction::cairn::inspect(root, None, request)?.valid,
        "changed owner projection reused a pinned identity",
    )
}

#[cfg(unix)]
fn require_symlink_isolation(
    first: &std::path::Path,
    second: &std::path::Path,
    request: &mut mneme_desktop::model::direction::cairn::Request,
) -> Result<(), String> {
    std::os::unix::fs::symlink(second.join("fact.txt"), first.join("symlink.txt")).map_err(err)?;
    request.files[0].path = "symlink.txt".to_owned();
    let result = mneme_desktop::model::direction::cairn::inspect(first, None, request)?;
    require(
        result
            .entries
            .iter()
            .find(|entry| entry.id == "fact")
            .is_some_and(|entry| entry.text.is_none()),
        "declared context followed a symlink outside its capability root",
    )
}

#[cfg(not(unix))]
fn require_symlink_isolation(
    _first: &std::path::Path,
    _second: &std::path::Path,
    _request: &mut mneme_desktop::model::direction::cairn::Request,
) -> Result<(), String> {
    Ok(())
}

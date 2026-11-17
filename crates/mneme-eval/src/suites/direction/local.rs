use super::*;
use mneme_desktop::model::direction::cairn::{self, FileRef, Guidance, OwnerProjection, Request, Root};
use mneme_notes::direction::selection::Authority;

pub(super) fn context(input: &Input) -> Result<(), String> {
    let first = tempfile::tempdir().map_err(err)?;
    let second = tempfile::tempdir().map_err(err)?;
    let policy = "Captured generated owner constraint; Mneme does not enforce it";
    for root in [first.path(), second.path()] {
        std::fs::write(root.join("fact.txt"), &input.objective).map_err(err)?;
        std::fs::write(root.join("policy.txt"), policy).map_err(err)?;
    }
    let mut request = Request { version: 1, policy_identity: "synthetic-owner-policy-v1".to_owned(), project_identity: "cedar".to_owned(),
        files: vec![FileRef { id: "fact".to_owned(), source_root: Root::Project, path: "fact.txt".to_owned(), required: true, priority: 20 },
            FileRef { id: "optional".to_owned(), source_root: Root::Lifecycle, path: "optional.txt".to_owned(), required: false, priority: 30 }],
        guidance: vec![Guidance { id: "guidance".to_owned(), text: input.problem.clone(), priority: 0 }],
        owner_projections: vec![OwnerProjection { id: "captured-native-context".to_owned(), source_root: Root::Project,
            path: "policy.txt".to_owned(), expected_digest: mneme_core::ContentDigest::of_source_bytes(policy.as_bytes()).to_hex(),
            owner: native("cairn", "ADR-001", "native-state-r1"), authority: Authority::PolicyConstraint, priority: 0 }] };
    let local = cairn::inspect(first.path(), None, &request)?;
    let relocated = cairn::inspect(second.path(), None, &request)?;
    require(local.valid && local.portable_identity == relocated.portable_identity, "optional absence blocked context or checkout path changed portable identity")?;
    require(local.entries.iter().map(|entry| entry.authority).collect::<Vec<_>>() == vec![
        Authority::PolicyConstraint, Authority::ProjectFact, Authority::ProjectFact, Authority::AdvisoryGuidance],
        "native policy, project facts and advisory guidance were collapsed or reordered")?;
    let owner = local.entries.first().ok_or("native projection missing")?;
    require(owner.owner.as_ref().is_some_and(|owner| owner.id == "ADR-001" && owner.revision == "native-state-r1")
        && local.entries.iter().all(|entry| !entry.enforced_here), "native ADR identity became local enforcement or was discarded")?;
    let absent = local.entries.iter().find(|entry| entry.id == "optional").ok_or("optional absence was omitted")?;
    require(absent.text.is_none() && !absent.required && absent.status.starts_with("unavailable"), "optional absence was filled or hidden")?;
    let portable = serde_json::to_value(&local.portable).map_err(err)?;
    require(portable.as_array().is_some_and(|entries| entries.iter().all(|entry| entry.get("text").is_none() && entry.get("absolute_path").is_none())),
        "portable context exported raw text or an absolute checkout path")?;
    let mut forged = portable.as_array().and_then(|entries| entries.first()).cloned().ok_or("portable entry missing")?;
    forged.as_object_mut().ok_or("portable entry is not an object")?.insert("text".to_owned(), serde_json::json!("not portable"));
    require(serde_json::from_value::<cairn::PortableEntry>(forged).is_err(), "portable admission accepted raw text")?;
    require(serde_json::from_value::<FileRef>(serde_json::json!({"id":"bad","source_root":"project","path":"fact.txt", "required":true,
        "priority":0,"authority":"policy_constraint"})).is_err(), "project file declaration forged a generated policy class")?;
    request.files[1].required = true;
    require(!cairn::inspect(first.path(), None, &request)?.valid, "required absence became nonblocking")?;
    request.files[1].required = false;
    for path in ["https://example.invalid/context", "../fact.txt", "/fact.txt", "a/./fact.txt", "a//fact.txt", "*.txt", "$HOME/fact.txt"] {
        request.files[0].path = path.to_owned();
        require(cairn::inspect(first.path(), None, &request).is_err(), "unsupported context input was read or silently omitted")?;
    }
    request.files[0].path = "fact.txt".to_owned();
    std::fs::write(first.path().join("policy.txt"), "changed owner projection").map_err(err)?;
    require(!cairn::inspect(first.path(), None, &request)?.valid, "changed owner projection reused a pinned identity")?;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(second.path().join("fact.txt"), first.path().join("symlink.txt")).map_err(err)?;
        request.files[0].path = "symlink.txt".to_owned();
        let result = cairn::inspect(first.path(), None, &request)?;
        require(result.entries.iter().find(|entry| entry.id == "fact").is_some_and(|entry| entry.text.is_none()),
            "declared context followed a symlink outside its capability root")?;
    }
    Ok(())
}

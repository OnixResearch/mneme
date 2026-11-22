//! Explicit private roots must survive the CLI-to-library transport cutover.
#![allow(clippy::expect_used)]

use super::*;

#[test]
fn identities_are_stable_per_private_device_and_do_not_disclose_the_secret() {
    let temporary = tempfile::tempdir().expect("fixture");
    let first = temporary.path().join("first");
    let second = temporary.path().join("second");
    let public = identity(&first, "phone").expect("first identity");
    assert_eq!(public, identity(&first, "phone").expect("same identity"));
    assert_ne!(
        public["publicKey"],
        identity(&second, "phone").expect("independent identity")["publicKey"]
    );
    let key = std::fs::read(first.join("devices/phone.key")).expect("private secret");
    assert_ne!(public["publicKey"].as_str(), Some(hex_bytes(&key).as_str()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(first.join("devices/phone.key"))
                .expect("metadata")
                .permissions()
                .mode()
                & 0o077,
            0
        );
    }
    assert!(identity(&first, "../shared-key").is_err());
}

#[test]
fn trust_remains_scope_bound_and_never_reads_a_key_from_the_shared_folder() {
    let temporary = tempfile::tempdir().expect("fixture");
    let config = temporary.path().join("private");
    let peer = identity(&temporary.path().join("peer-private"), "desktop").expect("peer identity");
    let key = peer["publicKey"].as_str().expect("public key");
    let scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "phone-notes").expect("scope");
    trust(
        &config,
        "desktop",
        key,
        std::collections::BTreeSet::from([scope]),
    )
    .expect("explicit trust");
    let document = read_trust(&config.join("trust.json")).expect("retained trust");
    assert_eq!(
        document.peers["desktop"].scopes,
        std::collections::BTreeSet::from(["user:phone-notes".to_owned()])
    );
    assert_eq!(document.peers["desktop"].public_key, key);
    assert!(
        trust(
            &config,
            "desktop",
            "malformed",
            std::collections::BTreeSet::new()
        )
        .is_err()
    );
    assert_eq!(
        read_trust(&config.join("trust.json"))
            .expect("unchanged trust")
            .peers["desktop"]
            .public_key,
        key
    );
}

#[test]
fn a_shared_root_must_not_contain_a_workspace_or_device_configuration() {
    let temporary = tempfile::tempdir().expect("fixture");
    let config = temporary.path().join("config");
    let workspace = temporary.path().join("workspace");
    let shared = temporary.path().join("shared");
    for root in [&config, &workspace, &shared] {
        std::fs::create_dir(root).expect("directory");
    }
    assert!(separate_roots(&config, &workspace, &shared, false).is_ok());
    assert!(separate_roots(&config, &workspace, temporary.path(), false).is_err());
    assert!(separate_roots(&config, &workspace, &workspace.join("exchange"), true).is_err());
    #[cfg(unix)]
    {
        let alias = temporary.path().join("alias");
        std::os::unix::fs::symlink(&config, &alias).expect("alias");
        assert!(separate_roots(&config, &workspace, &alias, false).is_err());
    }
}

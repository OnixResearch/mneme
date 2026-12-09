//! Integration tests for Wave 10 `mneme#178` Desktop:
//! 1. Three-way Merkle-ancestor note merge (auto-merge, structured hunk conflicts,
//!    and fail-closed erasure/forgetting ancestor barriers);
//! 2. Desktop P2P Pairing Tickets (`mneme.pairing-ticket/v1`), scoped peer trust
//!    persistence, monotonic attenuation, revocation, `PrivateOnly` confinement,
//!    and zero secret echo;
//! 3. Desktop Sync & Pairing command palette integration, semantic accessibility
//!    tree validation (0 violations), and headless `--render-shell` rendering.
#![allow(clippy::expect_used)]

use mneme_desktop::notes::folder::merge::{HunkChoice, MergeFallback, THREE_WAY_PROVENANCE};
use mneme_desktop::notes::p2p::{
    DEFAULT_TICKET_TTL_SECS, DiscoveryMode, P2pError, P2pSyncSettings, P2pSyncState, P2pSyncStore,
    PAIRING_TICKET_SCHEMA, PairingTicket, PeerAuthority, RelayMode, SYNC_SETTINGS_DIR,
    SyncCliAction, TicketValidationContext, build_cli_command, validate_relay_url,
};
use mneme_desktop::shell::accessibility::{FocusControl, HeadlessShell, Role, validate_tree};

const TEST_SCOPE: &str = "project:cedar";
const SEED_ACTOR: &str = "w10-test";

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

fn hex_endpoint(byte: u8) -> String {
    format!("{byte:02x}").repeat(32)
}

#[test]
fn three_way_non_overlapping_concurrent_edits_auto_merge_cleanly() {
    let temp = tempfile::tempdir().expect("folder");
    let folder = temp.path();
    let note_path = folder.join("Garden.md");
    let copy_name = "Garden.sync-conflict-20260501-101010-ABCDEFG.md";
    let copy_path = folder.join(copy_name);

    let v1_ancestor = "# Garden\n\nTop original.\n\nMiddle unchanged.\n\nBottom original.\n";
    let v2_local = "# Garden\n\nTop local edit.\n\nMiddle unchanged.\n\nBottom original.\n";
    let v2_remote = "# Garden\n\nTop original.\n\nMiddle unchanged.\n\nBottom remote edit.\n";
    let expected_merged =
        "# Garden\n\nTop local edit.\n\nMiddle unchanged.\n\nBottom remote edit.\n";

    std::fs::write(&note_path, v1_ancestor).expect("write v1");
    let vault =
        mneme_desktop::notes::Vault::ensure_folder(folder, SEED_ACTOR, scope()).expect("vault");
    let first = vault
        .sync_folder(&mneme_desktop::notes::folder::Scan::empty())
        .expect("initial sync");
    assert_eq!(first.added, 1);
    assert!(first.conflicts.is_empty());
    assert!(first.merged.is_empty());

    let ancestor_rev = vault
        .open_workspace_handle()
        .expect("ws")
        .current_revision()
        .expect("rev");

    // Local device edits top section and commits v2.
    let doc_id = vault
        .index()
        .expect("index")
        .at_path("Garden.md")
        .expect("garden")
        .document;
    let mut controller = vault.open_note(doc_id).expect("open note");
    controller.set_draft(v2_local).expect("draft");
    controller.save_draft().expect("save v2");
    drop(controller);

    // Sync tool drops a remote concurrent edit (from v1) beside Garden.md.
    std::fs::write(&copy_path, v2_remote).expect("write conflict copy");

    let second = vault.sync_folder(&first.scan).expect("three-way sync");
    assert!(
        second.conflicts.is_empty(),
        "non-overlapping edits must auto-merge with zero conflicts: {:?}",
        second.conflicts
    );
    assert_eq!(second.merged.len(), 1);
    let merged = &second.merged[0];
    assert_eq!(merged.path, "Garden.md");
    assert_eq!(merged.copy, copy_name);
    assert_eq!(merged.document, doc_id);
    assert_eq!(merged.ancestor_revision, ancestor_rev);
    assert_eq!(merged.provenance, THREE_WAY_PROVENANCE);
    assert!(merged.hunks_applied >= 2);
    assert!(
        !copy_path.exists(),
        "conflict copy must be deleted after clean three-way auto-merge"
    );
    assert_eq!(
        std::fs::read_to_string(&note_path).expect("read merged note"),
        expected_merged
    );
    assert_eq!(
        vault.index().expect("index").source(doc_id),
        Some(expected_merged)
    );

    // Subsequent sync sees a clean folder.
    let third = vault.sync_folder(&second.scan).expect("follow-up sync");
    assert_eq!(third.added, 0);
    assert_eq!(third.changed, 0);
    assert!(third.conflicts.is_empty());
    assert!(third.merged.is_empty());
}

#[test]
fn three_way_overlapping_hunks_surface_structured_conflict_and_settle_cleanly() {
    let temp = tempfile::tempdir().expect("folder");
    let folder = temp.path();
    let note_path = folder.join("Plan.md");
    let copy_name = "Plan.sync-conflict-20260501-120000-DEVICE2.md";
    let copy_path = folder.join(copy_name);

    let v1_ancestor =
        "# Plan\n\nIntro stable.\n\nAlpha original.\n\nMiddle stable.\n\nBeta original.\n";
    let v2_local =
        "# Plan\n\nIntro stable.\n\nAlpha local choice.\n\nMiddle stable.\n\nBeta original.\n";
    let v2_remote = "# Plan\n\nIntro stable.\n\nAlpha remote choice.\n\nMiddle stable.\n\nBeta remote addition.\n";

    std::fs::write(&note_path, v1_ancestor).expect("write v1");
    let vault =
        mneme_desktop::notes::Vault::ensure_folder(folder, SEED_ACTOR, scope()).expect("vault");
    let first = vault
        .sync_folder(&mneme_desktop::notes::folder::Scan::empty())
        .expect("sync v1");

    let doc_id = vault
        .index()
        .expect("index")
        .at_path("Plan.md")
        .expect("plan")
        .document;
    let mut controller = vault.open_note(doc_id).expect("open plan");
    controller.set_draft(v2_local).expect("draft");
    controller.save_draft().expect("save v2");
    drop(controller);

    std::fs::write(&copy_path, v2_remote).expect("write copy");
    let second = vault.sync_folder(&first.scan).expect("sync conflict");
    assert!(second.merged.is_empty());
    assert_eq!(second.conflicts.len(), 1);

    let conflict = &second.conflicts[0];
    let three_way = conflict
        .three_way
        .as_ref()
        .expect("structured three-way conflict expected");
    assert_eq!(
        three_way.hunks.len(),
        1,
        "only the overlapping Alpha hunk should conflict; non-overlapping Beta merges cleanly"
    );
    let hunk = &three_way.hunks[0];
    assert_eq!(hunk.index, 0);
    assert_eq!(hunk.ancestor_lines, vec!["Alpha original.\n"]);
    assert_eq!(hunk.local_lines, vec!["Alpha local choice.\n"]);
    assert_eq!(hunk.remote_lines, vec!["Alpha remote choice.\n"]);
    assert!(
        three_way.merged_preview.contains("Beta remote addition.\n"),
        "non-overlapping edit must already be integrated in the preview"
    );

    // Verify all per-hunk choice modes on the pure resolver.
    let keep_local = three_way
        .resolve_hunks(&[HunkChoice::KeepLocal])
        .expect("keep local");
    assert!(keep_local.contains("Alpha local choice.\n"));
    assert!(keep_local.contains("Beta remote addition.\n"));
    assert!(!keep_local.contains("<<<<<<<"));

    let keep_remote = three_way
        .resolve_hunks(&[HunkChoice::KeepRemote])
        .expect("keep remote");
    assert!(keep_remote.contains("Alpha remote choice.\n"));
    assert!(keep_remote.contains("Beta remote addition.\n"));

    let custom = three_way
        .resolve_hunks(&[HunkChoice::Custom("Alpha combined.\n".to_owned())])
        .expect("custom");
    assert!(custom.contains("Alpha combined.\n"));
    assert!(custom.contains("Beta remote addition.\n"));

    // Settle via Vault::settle_three_way_hunks(KeepBoth) and verify atomic cleanup.
    let review = conflict.review().expect("review token");
    let outcome = vault
        .settle_three_way_hunks(review, &[HunkChoice::KeepBoth])
        .expect("settle three-way hunks");
    assert!(outcome.contains("three-way merged"));
    assert!(!copy_path.exists());
    let final_text = std::fs::read_to_string(&note_path).expect("read settled");
    assert_eq!(
        final_text,
        "# Plan\n\nIntro stable.\n\nAlpha local choice.\nAlpha remote choice.\n\nMiddle stable.\n\nBeta remote addition.\n"
    );
    assert_eq!(
        vault.index().expect("index").source(doc_id),
        Some(final_text.as_str())
    );
}

#[test]
fn forgotten_or_erased_ancestor_never_resurrects_and_falls_back_to_two_way_review() {
    let temp = tempfile::tempdir().expect("folder");
    let folder = temp.path();
    let note_path = folder.join("Sensitive.md");
    let copy_name = "Sensitive.sync-conflict-20260501-130000-PEER9.md";
    let copy_path = folder.join(copy_name);

    let secret_sentinel = "ANCESTOR_FORGOTTEN_SECRET_994821";
    let v1_ancestor =
        format!("# Sensitive\n\n{secret_sentinel}\n\nTop original.\n\nBottom original.\n");
    let v2_local = "# Sensitive\n\nTop local.\n\nBottom original.\n";
    let v2_remote = "# Sensitive\n\nTop original.\n\nBottom remote.\n";

    std::fs::write(&note_path, &v1_ancestor).expect("write v1");
    let vault =
        mneme_desktop::notes::Vault::ensure_folder(folder, SEED_ACTOR, scope()).expect("vault");
    let first = vault
        .sync_folder(&mneme_desktop::notes::folder::Scan::empty())
        .expect("sync v1");

    let doc_id = vault
        .index()
        .expect("index")
        .at_path("Sensitive.md")
        .expect("doc")
        .document;
    let ancestor_doc_rev = vault
        .scoped_document(doc_id)
        .expect("v1 doc")
        .record
        .revision_id;

    // Commit v2 without the secret line.
    let mut controller = vault.open_note(doc_id).expect("open");
    controller.set_draft(v2_local).expect("draft");
    controller.save_draft().expect("save v2");
    drop(controller);

    // Apply a retention suppression on the v1 ancestor revision (simulating
    // a forget/withdrawal barrier targeting the ancestor revision).
    {
        let mut workspace = vault.open_workspace_handle().expect("ws");
        let generation = workspace.eligibility_generation().expect("gen");
        let delta = mneme_store::portability::PortableDelta {
            scope: scope(),
            remote_revision: workspace.current_revision().expect("rev"),
            remote_sequence: workspace.current_sequence().expect("seq"),
            revisions: Vec::new(),
            blobs: Vec::new(),
            retention: Some(mneme_store::portability::PortableRetentionState {
                generation: generation.saturating_add(1),
                suppressions: vec![mneme_store::portability::PortableSuppression {
                    target: doc_id,
                    revision: Some(ancestor_doc_rev),
                    target_kind: "document".to_owned(),
                    mode: mneme_store::SuppressionMode::Withdrawn,
                    content_digest: None,
                    generation: generation.saturating_add(1),
                }],
                prunings: Vec::new(),
                key_punctures: Vec::new(),
            }),
        };
        mneme_store::portability::ingest_delta(&delta, &mut workspace)
            .expect("ingest retention barrier");
    }

    // Drop a concurrent non-overlapping copy; three-way merge MUST fail closed
    // to two-way conflict review rather than using the erased/withdrawn ancestor.
    std::fs::write(&copy_path, v2_remote).expect("write copy");
    let report = vault.sync_folder(&first.scan).expect("sync after barrier");
    assert!(
        report.merged.is_empty(),
        "erased/suppressed ancestor must NEVER drive an automatic merge"
    );
    assert_eq!(report.conflicts.len(), 1);
    let conflict = &report.conflicts[0];
    assert!(conflict.three_way.is_none());
    assert_eq!(
        conflict.merge_fallback,
        Some(MergeFallback::AncestorForgottenOrErased)
    );
    assert!(copy_path.exists());

    // Confirm forgotten ancestor bytes never appear in note text or comparison.
    let disk_text = std::fs::read_to_string(&note_path).expect("read note");
    assert!(!disk_text.contains(secret_sentinel));
    let lines = conflict.comparison.as_ref().expect("two-way comparison");
    assert!(
        lines
            .iter()
            .all(|line| !line.text.contains(secret_sentinel))
    );
}

#[test]
fn pairing_ticket_codec_rejects_malformed_expired_cross_vault_overscoped_and_secret_bearing() {
    let vault_id = hex_endpoint(0xAA);
    let peer_endpoint = hex_endpoint(0x11);
    let now = 1_750_000_000_i64;
    let relay = "https://relay.private.example".to_owned();

    let private_settings = P2pSyncSettings {
        discovery_mode: DiscoveryMode::PrivateRendezvous,
        relay_mode: RelayMode::PrivateOnly,
        private_relay_urls: vec![relay.clone()],
        rendezvous_peers: vec![hex_endpoint(0x22)],
    };
    private_settings
        .validate()
        .expect("valid private-only settings");

    let ctx = TicketValidationContext {
        expected_vault_id: vault_id.clone(),
        allowed_scopes: vec![TEST_SCOPE.to_owned()],
        now_epoch_secs: now,
        settings: private_settings.clone(),
    };

    // 1. Valid ticket round-trip.
    let ticket = PairingTicket::new(
        &peer_endpoint,
        &vault_id,
        vec![TEST_SCOPE.to_owned()],
        DiscoveryMode::PrivateRendezvous,
        vec![relay.clone()],
        now + DEFAULT_TICKET_TTL_SECS,
    )
    .expect("construct ticket");
    assert_eq!(ticket.schema, PAIRING_TICKET_SCHEMA);
    let encoded = ticket.encode_text().expect("encode");
    let decoded = PairingTicket::decode_and_validate(&encoded, &ctx).expect("decode valid");
    assert_eq!(decoded, ticket);

    // 2. Malformed JSON / bad endpoint id / bad schema.
    assert!(matches!(
        PairingTicket::decode_and_validate("{not json", &ctx),
        Err(P2pError::MalformedTicket(_))
    ));
    let bad_endpoint_json = encoded.replace(&peer_endpoint, "not-a-hex-id");
    assert!(matches!(
        PairingTicket::decode_and_validate(&bad_endpoint_json, &ctx),
        Err(P2pError::MalformedTicket(_))
    ));

    // 3. Expired ticket rejected.
    let expired = PairingTicket::new(
        &peer_endpoint,
        &vault_id,
        vec![TEST_SCOPE.to_owned()],
        DiscoveryMode::PrivateRendezvous,
        vec![relay.clone()],
        now - 1,
    )
    .expect("build expired")
    .encode_text()
    .expect("encode expired");
    assert_eq!(
        PairingTicket::decode_and_validate(&expired, &ctx),
        Err(P2pError::TicketExpired)
    );

    // 4. Cross-vault ticket rejected.
    let other_vault = PairingTicket::new(
        &peer_endpoint,
        &hex_endpoint(0xBB),
        vec![TEST_SCOPE.to_owned()],
        DiscoveryMode::PrivateRendezvous,
        vec![relay.clone()],
        now + 600,
    )
    .expect("other vault")
    .encode_text()
    .expect("encode other vault");
    assert_eq!(
        PairingTicket::decode_and_validate(&other_vault, &ctx),
        Err(P2pError::CrossVaultTicket)
    );

    // 5. Over-scoped ticket rejected.
    let over_scoped = PairingTicket::new(
        &peer_endpoint,
        &vault_id,
        vec![TEST_SCOPE.to_owned(), "project:other".to_owned()],
        DiscoveryMode::PrivateRendezvous,
        vec![relay.clone()],
        now + 600,
    )
    .expect("over-scoped")
    .encode_text()
    .expect("encode over-scoped");
    assert!(matches!(
        PairingTicket::decode_and_validate(&over_scoped, &ctx),
        Err(P2pError::OverScopedTicket(_))
    ));

    // 6. Secret-bearing payload rejected with ZERO secret echo in error display.
    let secret_payload = format!(
        r#"{{"schema":"{PAIRING_TICKET_SCHEMA}","endpoint_id":"{peer_endpoint}","vault_id":"{vault_id}","scopes":["{TEST_SCOPE}"],"discovery_mode":"offline-loopback","relay_urls":[],"expires_at":{},"secret_key":"SUPER_SECRET_HEX_9999"}}"#,
        now + 600
    );
    let err = PairingTicket::decode_and_validate(&secret_payload, &ctx)
        .expect_err("secret-bearing ticket must be refused");
    assert_eq!(err, P2pError::SecretMaterialRejected);
    let err_text = err.to_string();
    assert!(!err_text.contains("SUPER_SECRET_HEX_9999"));
    assert!(!err_text.contains("secret_key"));

    // 7. PrivateOnly refuses ambient discovery (mdns-only / mdns-and-dht) and unlisted relays.
    for ambient in [DiscoveryMode::MdnsOnly, DiscoveryMode::MdnsAndDht] {
        let bad_settings = P2pSyncSettings {
            discovery_mode: ambient,
            relay_mode: RelayMode::PrivateOnly,
            private_relay_urls: vec![relay.clone()],
            rendezvous_peers: Vec::new(),
        };
        assert!(
            matches!(bad_settings.validate(), Err(P2pError::PolicyViolation(_))),
            "PrivateOnly must refuse ambient discovery {ambient:?}"
        );

        let ambient_ticket = PairingTicket::new(
            &peer_endpoint,
            &vault_id,
            vec![TEST_SCOPE.to_owned()],
            ambient,
            vec![relay.clone()],
            now + 600,
        )
        .expect("ambient ticket")
        .encode_text()
        .expect("encode");
        assert!(matches!(
            PairingTicket::decode_and_validate(&ambient_ticket, &ctx),
            Err(P2pError::PolicyViolation(_))
        ));
    }

    let unlisted_relay_ticket = PairingTicket::new(
        &peer_endpoint,
        &vault_id,
        vec![TEST_SCOPE.to_owned()],
        DiscoveryMode::PrivateRendezvous,
        vec!["https://unlisted.relay.example".to_owned()],
        now + 600,
    )
    .expect("unlisted relay")
    .encode_text()
    .expect("encode");
    assert!(matches!(
        PairingTicket::decode_and_validate(&unlisted_relay_ticket, &ctx),
        Err(P2pError::PolicyViolation(_))
    ));
}

#[test]
fn peer_trust_enroll_attenuate_revoke_persists_across_reload_and_builds_zero_secret_cli() {
    let dir = tempfile::tempdir().expect("workspace");
    let local_id = hex_endpoint(0x01);
    let peer_id = hex_endpoint(0x02);
    let vault_id = hex_endpoint(0x03);
    let now = 1_750_000_000_i64;

    let mut state = P2pSyncState::fresh(local_id.clone(), vault_id.clone()).expect("fresh");
    let private_settings = P2pSyncSettings {
        discovery_mode: DiscoveryMode::PrivateRendezvous,
        relay_mode: RelayMode::PrivateOnly,
        private_relay_urls: vec!["https://relay.private.example".to_owned()],
        rendezvous_peers: vec![hex_endpoint(0x04)],
    };
    state
        .update_settings(private_settings.clone())
        .expect("update settings");

    let ticket = PairingTicket::new(
        &peer_id,
        &vault_id,
        vec![TEST_SCOPE.to_owned(), "project:oak".to_owned()],
        DiscoveryMode::PrivateRendezvous,
        vec!["https://relay.private.example".to_owned()],
        now + 3600,
    )
    .expect("ticket");

    // Enroll peer at SyncPush.
    let enrolled = state
        .enroll_peer(&ticket, "Workstation", PeerAuthority::SyncPush, 3)
        .expect("enroll");
    assert_eq!(enrolled.authority, PeerAuthority::SyncPush);
    assert!(!enrolled.revoked);
    assert_eq!(enrolled.forget_barrier_generation, 3);

    // Attenuation must refuse scope widening or authority escalation.
    assert!(matches!(
        state.attenuate_peer(
            &peer_id,
            vec![TEST_SCOPE.to_owned(), "project:ungranted".to_owned()],
            PeerAuthority::SyncPull,
        ),
        Err(P2pError::OverScopedTicket(_))
    ));
    let attenuated = state
        .attenuate_peer(
            &peer_id,
            vec![TEST_SCOPE.to_owned()],
            PeerAuthority::SyncPull,
        )
        .expect("attenuate");
    assert_eq!(attenuated.authority, PeerAuthority::SyncPull);
    assert_eq!(attenuated.scopes, vec![TEST_SCOPE.to_owned()]);
    assert!(matches!(
        state.attenuate_peer(
            &peer_id,
            vec![TEST_SCOPE.to_owned()],
            PeerAuthority::SyncPush
        ),
        Err(P2pError::PolicyViolation(_))
    ));

    // Persist atomically and reload from disk.
    P2pSyncStore::save(dir.path(), &state).expect("save");
    let mut reloaded =
        P2pSyncStore::load(dir.path(), local_id.clone(), vault_id.clone()).expect("reload");
    assert_eq!(reloaded, state);

    // Verify forget-barrier projection & CLI command builder emit zero secrets.
    let summary = reloaded.status_summary(dir.path(), TEST_SCOPE, 5, 1, 2, 3);
    assert_eq!(summary.enrolled_peers, 1);
    assert_eq!(summary.active_peers, 1);
    assert_eq!(summary.revoked_peers, 0);
    assert_eq!(summary.peers_behind_forget_barrier, 1);
    assert_eq!(summary.pending_three_way_conflicts, 1);
    assert_eq!(summary.auto_merged_count, 3);
    let doctor_cmd = build_cli_command(
        SyncCliAction::Doctor,
        dir.path(),
        TEST_SCOPE,
        &private_settings,
        Some(&peer_id),
    )
    .expect("doctor cmd");
    let joined = doctor_cmd.join(" ");
    assert!(joined.contains("mneme sync doctor"));
    assert!(joined.contains("--discovery private-rendezvous"));
    assert!(joined.contains("--relay-mode private-only"));
    assert!(joined.contains("--relay-url https://relay.private.example"));
    assert!(joined.contains("--topic-key-file <TOPIC_KEY_PATH>"));
    assert!(!joined.contains("secret_key"));

    // Revoke peer, save, reload, and verify re-enrollment is refused fail-closed.
    reloaded.revoke_peer(&peer_id, 5).expect("revoke");
    P2pSyncStore::save(dir.path(), &reloaded).expect("save revoked");
    let mut after_revoke =
        P2pSyncStore::load(dir.path(), local_id, vault_id).expect("reload revoked");
    assert!(after_revoke.peers[0].revoked);
    assert_eq!(after_revoke.peers[0].forget_barrier_generation, 5);
    assert!(matches!(
        after_revoke.enroll_peer(&ticket, "Workstation", PeerAuthority::ReadOnly, 5),
        Err(P2pError::PeerConflict(_))
    ));
}

#[test]
fn opening_p2p_sync_panel_via_command_palette_projects_valid_a11y_tree_and_renders_headlessly() {
    let dir = tempfile::tempdir().expect("workspace");
    let vault =
        mneme_desktop::notes::Vault::ensure(dir.path(), SEED_ACTOR, scope()).expect("vault");
    let note = vault
        .create_note("Sync Overview", mneme_notes::Format::Markdown)
        .expect("note");
    let mut ctrl = vault.open_note(note).expect("open note");
    ctrl.set_draft("# Sync Overview\n\nLocal notes ready for P2P sync.\n")
        .expect("draft");
    ctrl.save_draft().expect("save");
    drop(ctrl);

    let mut shell = HeadlessShell::open(dir.path(), TEST_SCOPE).expect("open shell");
    assert!(!shell.is_sync_panel_open());

    // Open Sync & Pairing via the real Command Palette.
    let executed = shell
        .run_palette_command("Open P2P Sync")
        .expect("execute command palette entry");
    assert_eq!(executed, "Open P2P Sync & Pairing");
    assert!(shell.is_sync_panel_open());

    // Validate accessibility tree has 0 violations and exposes landmarks & focus controls.
    let tree = shell.accessibility_tree();
    let violations = validate_tree(&tree);
    assert!(
        violations.is_empty(),
        "expected 0 accessibility violations in Sync & Pairing view, got {violations:?}"
    );
    let heading = tree
        .find_by_key("mneme.sync.heading")
        .expect("sync heading node");
    assert_eq!(heading.role, Role::Heading);
    assert!(tree.find_by_key("mneme.sync.status").is_some());
    assert!(tree.find_by_key("mneme.sync.peers").is_some());
    assert!(
        shell
            .focus_order()
            .contains(&FocusControl::SyncExportTicket)
    );
    assert!(shell.focus_order().contains(&FocusControl::SyncEnrollPeer));

    // Export a pairing ticket via the command palette and confirm zero secrets.
    let exported_cmd = shell
        .run_palette_command("Export Pairing Ticket")
        .expect("export ticket command");
    assert_eq!(exported_cmd, "Export Pairing Ticket");
    let ticket_text = shell.exported_pairing_ticket();
    assert!(ticket_text.contains(PAIRING_TICKET_SCHEMA));
    assert!(!ticket_text.to_ascii_lowercase().contains("secret"));

    // Re-validate accessibility tree and render headlessly without panic!
    let audit = shell.audit();
    assert!(
        audit.is_clean(),
        "sync panel audit must be clean: violations={:?} contrast={:?}",
        audit.violations,
        audit.contrast_errors
    );
    let digest = shell
        .render_headless()
        .expect("headless software render of Sync & Pairing panel");
    assert!(!digest.is_empty());

    // Escape closes the Sync & Pairing panel cleanly.
    shell.press_escape();
    assert!(!shell.is_sync_panel_open());
}

#[test]
fn relay_url_validation_refuses_loopback_prefix_spoofing_and_enforces_custom_allowlist() {
    // M1: Non-loopback plaintext hosts sharing a loopback prefix MUST be refused.
    for spoofed in [
        "http://localhost.evil.com",
        "http://localhost.evil.com/relay",
        "http://127.0.0.1.attacker.net",
        "http://127.0.0.1.attacker.net:8080/path",
        "http://[::1].evil.com",
        "http://localhost:0",
        "http://localhost:notaport",
        "http://127.0.0.1:99999",
        "https://",
        "https:///path",
        "https://:443",
    ] {
        assert!(
            validate_relay_url(spoofed).is_err(),
            "must refuse spoofed/malformed relay URL {spoofed:?}"
        );
    }

    // Valid loopback HTTP and HTTPS URLs are accepted and normalized.
    assert_eq!(
        validate_relay_url("http://127.0.0.1:8080/relay/").expect("loopback ip"),
        "http://127.0.0.1:8080/relay"
    );
    assert_eq!(
        validate_relay_url("http://localhost:3340").expect("localhost port"),
        "http://localhost:3340"
    );
    assert_eq!(
        validate_relay_url("http://[::1]/").expect("ipv6 loopback"),
        "http://[::1]"
    );
    assert_eq!(
        validate_relay_url("https://relay.example.org/").expect("https relay"),
        "https://relay.example.org"
    );

    // m1: Custom relay mode enforces allowlist and tolerates trailing-slash differences.
    let vault_id = hex_endpoint(0xCC);
    let peer_id = hex_endpoint(0xDD);
    let now = 1_750_000_000_i64;
    let custom_settings = P2pSyncSettings {
        discovery_mode: DiscoveryMode::OfflineLoopback,
        relay_mode: RelayMode::Custom,
        private_relay_urls: vec!["https://relay.custom.example/".to_owned()],
        rendezvous_peers: Vec::new(),
    };
    let ctx = TicketValidationContext {
        expected_vault_id: vault_id.clone(),
        allowed_scopes: vec![TEST_SCOPE.to_owned()],
        now_epoch_secs: now,
        settings: custom_settings,
    };
    let unlisted = PairingTicket::new(
        &peer_id,
        &vault_id,
        vec![TEST_SCOPE.to_owned()],
        DiscoveryMode::OfflineLoopback,
        vec!["https://rogue.relay.example".to_owned()],
        now + 600,
    )
    .expect("ticket")
    .encode_text()
    .expect("encode");
    assert!(matches!(
        PairingTicket::decode_and_validate(&unlisted, &ctx),
        Err(P2pError::PolicyViolation(_))
    ));
    let listed = PairingTicket::new(
        &peer_id,
        &vault_id,
        vec![TEST_SCOPE.to_owned()],
        DiscoveryMode::OfflineLoopback,
        vec!["https://relay.custom.example".to_owned()],
        now + 600,
    )
    .expect("ticket")
    .encode_text()
    .expect("encode");
    assert!(PairingTicket::decode_and_validate(&listed, &ctx).is_ok());
}

#[test]
fn p2p_store_enforces_private_dir_mode_vault_endpoint_binding_and_monotonic_barriers() {
    let dir = tempfile::tempdir().expect("workspace");
    let local_id = hex_endpoint(0x10);
    let peer_id = hex_endpoint(0x20);
    let vault_id = hex_endpoint(0x30);
    let other_vault_id = hex_endpoint(0x31);
    let other_local_id = hex_endpoint(0x11);
    let now = 1_750_000_000_i64;

    let mut state = P2pSyncState::fresh(local_id.clone(), vault_id.clone()).expect("fresh");

    // m1: enroll_peer itself rejects cross-vault tickets even without decode_and_validate.
    let foreign_ticket = PairingTicket::new(
        &peer_id,
        &other_vault_id,
        vec![TEST_SCOPE.to_owned()],
        DiscoveryMode::OfflineLoopback,
        Vec::new(),
        now + 600,
    )
    .expect("foreign ticket");
    assert_eq!(
        state.enroll_peer(&foreign_ticket, "Rogue", PeerAuthority::ReadOnly, 1),
        Err(P2pError::CrossVaultTicket)
    );

    // Enroll valid peer and verify m3: sanitized revision + monotonic forget barrier.
    let valid_ticket = PairingTicket::new(
        &peer_id,
        &vault_id,
        vec![TEST_SCOPE.to_owned()],
        DiscoveryMode::OfflineLoopback,
        Vec::new(),
        now + 600,
    )
    .expect("valid ticket");
    state
        .enroll_peer(&valid_ticket, "Laptop", PeerAuthority::SyncPull, 10)
        .expect("enroll");
    state.record_sync_outcome(Some(&peer_id), Some("secret_key=oops"), 4, "synced");
    assert_eq!(
        state.peers[0].last_synced_revision, None,
        "secret-bearing revision must be dropped"
    );
    assert_eq!(
        state.peers[0].forget_barrier_generation, 10,
        "forget_barrier_generation must never regress"
    );
    state.record_sync_outcome(Some(&peer_id), Some("rev-42\n\x00"), 14, "synced ok");
    assert_eq!(
        state.peers[0].last_synced_revision.as_deref(),
        Some("rev-42")
    );
    assert_eq!(state.peers[0].forget_barrier_generation, 14);

    // M3: Save creates sync/ with 0o700 and refuses swapped vault_id / local_endpoint_id on load.
    P2pSyncStore::save(dir.path(), &state).expect("save");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(dir.path().join(SYNC_SETTINGS_DIR))
            .expect("sync dir metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700, "sync directory must be private (0o700)");
    }
    assert_eq!(
        P2pSyncStore::load(dir.path(), local_id.clone(), other_vault_id),
        Err(P2pError::CrossVaultTicket)
    );
    assert!(matches!(
        P2pSyncStore::load(dir.path(), other_local_id, vault_id),
        Err(P2pError::InvalidSettings(_))
    ));
}

#[test]
fn three_way_hunk_resolution_ignores_literal_diff3_prose_and_preserves_newlines() {
    let temp = tempfile::tempdir().expect("folder");
    let folder = temp.path();
    let note_path = folder.join("Docs.md");
    let copy_name = "Docs.sync-conflict-20260501-140000-DEV3.md";
    let copy_path = folder.join(copy_name);

    // Note prose intentionally quotes an identical diff3 block inside a code example
    // BEFORE the real conflicting line under `## Real Section`.
    let literal_example = "```text\n<<<<<<< ours\nLocal line\n||||||| base\nBase line\n=======\nRemote line\n>>>>>>> theirs\n```\n";
    let v1_ancestor = format!("# Docs\n\n{literal_example}\n## Real Section\nBase line\nFooter.\n");
    let v2_local = format!("# Docs\n\n{literal_example}\n## Real Section\nLocal line\nFooter.\n");
    let v2_remote = format!("# Docs\n\n{literal_example}\n## Real Section\nRemote line\nFooter.\n");

    std::fs::write(&note_path, &v1_ancestor).expect("write v1");
    let vault =
        mneme_desktop::notes::Vault::ensure_folder(folder, SEED_ACTOR, scope()).expect("vault");
    let first = vault
        .sync_folder(&mneme_desktop::notes::folder::Scan::empty())
        .expect("sync v1");

    let doc_id = vault
        .index()
        .expect("index")
        .at_path("Docs.md")
        .expect("docs")
        .document;
    let mut ctrl = vault.open_note(doc_id).expect("open");
    ctrl.set_draft(v2_local).expect("draft");
    ctrl.save_draft().expect("save");
    drop(ctrl);

    std::fs::write(&copy_path, &v2_remote).expect("write copy");
    let second = vault.sync_folder(&first.scan).expect("sync conflict");
    assert_eq!(second.conflicts.len(), 1);
    let three_way = second.conflicts[0]
        .three_way
        .as_ref()
        .expect("structured three-way conflict");
    assert_eq!(three_way.hunks.len(), 1);

    // Custom replacement without trailing newline must still separate from `Footer.\n`
    // AND must leave the earlier literal diff3 example prose completely intact!
    let resolved = three_way
        .resolve_hunks(&[HunkChoice::Custom(
            "Combined without trailing nl".to_owned(),
        )])
        .expect("resolve custom");
    assert_eq!(
        resolved,
        format!(
            "# Docs\n\n{literal_example}\n## Real Section\nCombined without trailing nl\nFooter.\n"
        )
    );
}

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
    PAIRING_TICKET_SCHEMA, PairingTicket, PeerAuthority, RelayMode, SyncCliAction,
    TicketValidationContext, build_cli_command,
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

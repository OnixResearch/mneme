use super::*;

fn sample_spark(kind: &'static str, key: &str, left: &str, right: &str) -> NearBridgeSpark {
    NearBridgeSpark {
        kind,
        bridge_key: key.to_owned(),
        score: 5.5,
        left: SparkEndpoint {
            vault: "primary".to_owned(),
            scope: "project:a".to_owned(),
            record_id: left.to_owned(),
            label: format!("Left {left}"),
        },
        right: SparkEndpoint {
            vault: "peer".to_owned(),
            scope: "project:b".to_owned(),
            record_id: right.to_owned(),
            label: format!("Right {right}"),
        },
        reason: "test bridge".to_owned(),
    }
}

#[test]
fn diversity_cap_prevents_single_bridge_key_monopoly() {
    let candidates = vec![
        sample_spark("cross_vault_identifier", "arXiv:1111", "a1", "b1"),
        sample_spark("cross_vault_identifier", "arXiv:1111", "a2", "b2"),
        sample_spark("cross_vault_identifier", "arXiv:1111", "a3", "b3"),
        sample_spark("cross_vault_identifier", "arXiv:2222", "a4", "b4"),
        sample_spark("platonic_theory_code", "semiring", "c1", "d1"),
    ];
    let state = SparksStateFile::default();
    let (surfaced, _) = filter_delta_sparks(
        &candidates,
        "rev-1",
        &state,
        DeltaFilterOptions {
            now_secs: 1000,
            include_seen: false,
            limit: 8,
            max_per_key: 2,
            max_per_kind: 4,
        },
    );
    let key1_count = surfaced
        .iter()
        .filter(|s| s.bridge_key == "arXiv:1111")
        .count();
    assert_eq!(key1_count, 2);
    assert_eq!(surfaced.len(), 4);
}

#[test]
fn multi_kind_quota_and_normalized_title_dedup() {
    let mut dup1 = sample_spark("cross_vault_identifier", "arXiv:2611.05306", "w1", "r1");
    dup1.right.label = "You don\u{2019}t need long context".to_owned();
    let mut dup2 = sample_spark("cross_vault_identifier", "arXiv:2611.05306", "w1", "r2");
    dup2.right.label = "You Don't Need Long Context".to_owned();
    let id3 = sample_spark("cross_vault_identifier", "arXiv:3333", "w2", "r3");
    let id4 = sample_spark("cross_vault_identifier", "arXiv:4444", "w3", "r4");
    let term1 = sample_spark("cross_vault_term", "semiring", "w4", "r5");
    let plat1 = sample_spark("platonic_theory_code", "datalog", "w5", "r6");

    let candidates = vec![dup1, dup2, id3, id4, term1, plat1];
    let state = SparksStateFile::default();
    let (surfaced, _) = filter_delta_sparks(
        &candidates,
        "rev-1",
        &state,
        DeltaFilterOptions {
            now_secs: 1000,
            include_seen: false,
            limit: 4,
            max_per_key: 2,
            max_per_kind: 2,
        },
    );
    assert_eq!(surfaced.len(), 4);
    let id_count = surfaced
        .iter()
        .filter(|s| s.kind == "cross_vault_identifier")
        .count();
    assert_eq!(
        id_count, 2,
        "per-kind quota should reserve room for other kinds"
    );
    assert!(surfaced.iter().any(|s| s.kind == "cross_vault_term"));
    assert!(surfaced.iter().any(|s| s.kind == "platonic_theory_code"));
    let long_ctx = surfaced
        .iter()
        .filter(|s| normalize_title_key(&s.right.label) == "you dont need long context")
        .count();
    assert_eq!(
        long_ctx, 1,
        "smart-quote/case duplicate bookmark must collapse"
    );
}

#[test]
fn spark_id_is_symmetric_and_deterministic() {
    let s1 = sample_spark("cross_vault_term", "datalog", "aaa", "bbb");
    let mut s2 = s1.clone();
    std::mem::swap(&mut s2.left, &mut s2.right);
    assert_eq!(deterministic_spark_id(&s1), deterministic_spark_id(&s2));
    assert!(deterministic_spark_id(&s1).starts_with("spk_"));
}

#[test]
fn dismiss_suppresses_at_same_revision_and_reinstates_on_new_revision() {
    let spark = sample_spark("swanson_abc_bridge", "mediator-x", "111", "222");
    let entry = SparkTriageEntry {
        spark_id: deterministic_spark_id(&spark),
        status: "dismissed".to_owned(),
        vault_revision: "rev-1".to_owned(),
        bridge_key: spark.bridge_key,
        kind: spark.kind.to_owned(),
        left_label: spark.left.label,
        right_label: spark.right.label,
        left_vault: "primary".to_owned(),
        left_scope: "project:a".to_owned(),
        left_record_id: "111".to_owned(),
        right_vault: "peer".to_owned(),
        right_scope: "project:b".to_owned(),
        right_record_id: "222".to_owned(),
        updated_epoch_secs: 1000,
        defer_until_epoch_secs: None,
        note: None,
    };
    assert!(should_suppress(&entry, "rev-1", 1010, false));
    assert!(!should_suppress(&entry, "rev-2", 1010, false));
}

#[test]
fn defer_respects_cooldown_window_and_inbox_renders_triage_commands() {
    let spark = sample_spark("tension_bridge", "semiring+datalog", "111", "222");
    let id = deterministic_spark_id(&spark);
    let entry = SparkTriageEntry {
        spark_id: id.clone(),
        status: "deferred".to_owned(),
        vault_revision: "rev-1".to_owned(),
        bridge_key: spark.bridge_key.clone(),
        kind: spark.kind.to_owned(),
        left_label: spark.left.label.clone(),
        right_label: spark.right.label.clone(),
        left_vault: "primary".to_owned(),
        left_scope: "project:a".to_owned(),
        left_record_id: "111".to_owned(),
        right_vault: "peer".to_owned(),
        right_scope: "project:b".to_owned(),
        right_record_id: "222".to_owned(),
        updated_epoch_secs: 1000,
        defer_until_epoch_secs: Some(2000),
        note: None,
    };
    assert!(should_suppress(&entry, "rev-1", 1500, false));
    assert!(!should_suppress(&entry, "rev-1", 2500, false));

    let report = SparksScanReport {
        vault: "/tmp/v".to_owned(),
        revision: "rev-1".to_owned(),
        state_file: "/tmp/s.json".to_owned(),
        inbox_adoc: None,
        total_candidates: 1,
        suppressed_count: 0,
        new_count: 1,
        sparks: vec![SurfacedSpark {
            spark_id: id.clone(),
            is_new: true,
            kind: spark.kind.to_owned(),
            bridge_key: spark.bridge_key,
            score: spark.score,
            left: spark.left,
            right: spark.right,
            reason: spark.reason,
        }],
        tension_hotspot_count: 1,
        unbound_gold_count: 2,
    };
    let adoc = render_inbox_adoc(&report);
    assert!(adoc.contains(&format!(
        "mneme explore sparks triage accept {id} --workspace /tmp/v"
    )));
    assert!(adoc.contains("tension_bridge"));
}

#[test]
fn tension_bridge_filters_generic_boilerplate_and_admits_rare_terms()
-> Result<(), Box<dyn std::error::Error>> {
    let scope = parse_scope_id("user:bookmarks")?;
    let make_doc = |id: u8, title: &str, terms: &[&str]| PeerDocLite {
        record_id: mneme_core::RecordId::from_bytes([id; 16]),
        scope: scope.clone(),
        title: title.to_owned(),
        terms: terms.iter().map(|t| ((*t).to_owned(), 1u32)).collect(),
        external_ids: BTreeSet::new(),
    };
    let mut docs: Vec<PeerDocLite> = (1..=12)
        .map(|i| make_doc(i, "Generic Agent Note", &["agent", "final", "spark"]))
        .collect();
    docs.push(make_doc(
        99,
        "Provenance Semiring Contraction",
        &["hansson", "semiring", "contraction"],
    ));
    let peers = vec![PeerSnapshot {
        name: "x-bookmarks".to_owned(),
        entities: Vec::new(),
        docs,
    }];
    let hotspots = vec![
        TensionHotspot {
            record_id: "01".repeat(16),
            scope: "project:rsi".to_owned(),
            subject: "s1".to_owned(),
            subject_label: Some("Wave S3 Agent Spark".to_owned()),
            predicate: "final-verdict".to_owned(),
            lifecycle: "accepted".to_owned(),
            argumentation_status: "in".to_owned(),
            independent_supports: 1,
            shared_ancestry: false,
            defeater_count: 0,
            conflict_group_size: 1,
            score: 1.5,
            kinds: vec!["low_corroboration"],
            reasons: vec!["low corroboration".to_owned()],
        },
        TensionHotspot {
            record_id: "02".repeat(16),
            scope: "project:rsi".to_owned(),
            subject: "s2".to_owned(),
            subject_label: Some("Hansson Semiring Contraction".to_owned()),
            predicate: "soundness".to_owned(),
            lifecycle: "accepted".to_owned(),
            argumentation_status: "contested".to_owned(),
            independent_supports: 1,
            shared_ancestry: false,
            defeater_count: 1,
            conflict_group_size: 2,
            score: 2.0,
            kinds: vec!["disputed"],
            reasons: vec!["open defeater".to_owned()],
        },
    ];
    let mut out = BTreeMap::new();
    collect_tension_bridge_sparks("primary", &hotspots, &peers, &mut out);
    assert_eq!(out.len(), 1, "boilerplate tension should be filtered out");
    let spark = out.values().next().ok_or("missing rare tension bridge")?;
    assert_eq!(spark.right.label, "Provenance Semiring Contraction");
    Ok(())
}

#[test]
fn swanson_abc_discovers_unlinked_two_hop_bridge() -> Result<(), Box<dyn std::error::Error>> {
    let scope_a = parse_scope_id("project:alpha")?;
    let scope_b = parse_scope_id("project:beta")?;
    let id_a = mneme_core::RecordId::from_bytes([1u8; 16]);
    let id_m = mneme_core::RecordId::from_bytes([2u8; 16]);
    let id_c = mneme_core::RecordId::from_bytes([3u8; 16]);
    let rev = mneme_core::RevisionId::from_bytes([9u8; 16]);
    let ent = |record_id, scope: &mneme_core::ScopeId, label: &str| mneme_store::EntityMetadata {
        record_id,
        revision_id: rev,
        scope: scope.clone(),
        entity_type: "concept".to_owned(),
        label: label.to_owned(),
        external_id: None,
    };
    let entities = vec![
        ent(id_a, &scope_a, "Alpha Theorem"),
        ent(id_m, &scope_a, "Shared Mediator"),
        ent(id_c, &scope_b, "Beta Kernel"),
    ];
    let rel = |rid: u8, from_id, to_id| mneme_store::RelationMetadata {
        record_id: mneme_core::RecordId::from_bytes([rid; 16]),
        revision_id: rev,
        scope: scope_a.clone(),
        relation_type: "relates".to_owned(),
        from_id: Some(from_id),
        to_id: Some(to_id),
    };
    let relations = vec![rel(10, id_a, id_m), rel(11, id_m, id_c)];
    let mut linked = BTreeSet::new();
    linked.insert((id_a, id_m));
    linked.insert((id_m, id_a));
    linked.insert((id_m, id_c));
    linked.insert((id_c, id_m));

    let mut out = BTreeMap::new();
    collect_swanson_abc_sparks("primary", None, &entities, &relations, &linked, &mut out);
    assert_eq!(out.len(), 1);
    let spark = out.values().next().ok_or("missing swanson spark")?;
    assert_eq!(spark.kind, "swanson_abc_bridge");
    assert_eq!(spark.bridge_key, "Shared Mediator");
    Ok(())
}

#[test]
fn materialize_accepted_spark_commits_durable_relation_idempotently()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let scope = parse_scope_id("project:demo")?;
    let left_id = mneme_core::RecordId::from_bytes([7u8; 16]);
    let mut ws =
        mneme_store::Workspace::create(tmp.path(), mneme_store::WorkspaceConfig::default())?;
    let base = ws.current_revision()?;
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "test".to_owned(),
        scope: scope.clone(),
        idempotency_key: "seed-left".to_owned(),
        records: vec![build_stub_entity_draft(
            left_id,
            &scope,
            "local:doc1",
            "Local Doc",
        )],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;
    drop(ws);

    let entry = SparkTriageEntry {
        spark_id: "spk_1122334455667788".to_owned(),
        status: "accepted".to_owned(),
        vault_revision: base.to_hex(),
        bridge_key: "arXiv:2605.15156".to_owned(),
        kind: "cross_vault_identifier".to_owned(),
        left_label: "Local Doc".to_owned(),
        right_label: "MeMo Paper".to_owned(),
        left_vault: "primary".to_owned(),
        left_scope: "project:demo".to_owned(),
        left_record_id: left_id.to_hex(),
        right_vault: "x-bookmarks".to_owned(),
        right_scope: "user:bookmarks".to_owned(),
        right_record_id: "0a".repeat(16),
        updated_epoch_secs: 1000,
        defer_until_epoch_secs: None,
        note: None,
    };
    let first = materialize_accepted_spark(tmp.path(), &entry, "human")?;
    assert_eq!(first["committed"], true);
    let second = materialize_accepted_spark(tmp.path(), &entry, "human")?;
    assert_eq!(second["committed"], false);
    assert_eq!(second["alreadyExists"], true);

    let cairn_dir = tmp.path().join("cairn-changes");
    let emitted = super::super::sparks_bridge::emit_cairn_change_proposal(&cairn_dir, &entry)?;
    let emitted_path = std::path::Path::new(&emitted);
    assert!(emitted_path.join("proposal.md").is_file());
    assert!(emitted_path.join("tasks.md").is_file());
    let proposal = std::fs::read_to_string(emitted_path.join("proposal.md"))?;
    assert!(proposal.contains("spk_1122334455667788"));
    assert!(proposal.contains("arXiv:2605.15156"));
    assert_eq!(
        super::super::sparks_bridge::arch_tokens("Coordinator::validate_retained_source"),
        vec!["coordinator", "retained", "source", "validate"]
    );
    Ok(())
}

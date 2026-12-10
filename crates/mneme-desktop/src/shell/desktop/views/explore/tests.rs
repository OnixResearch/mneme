//! Headless rendering, visual diff, and Iced widget event-routing tests for
//! all seven Explore desktop surfaces built on upstream `rats` themed primitives.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::design;

use super::dto::{
    BridgeSpark, CounterfactualImpact, CounterfactualView, DiffLineKind, DiffViewMode,
    ExploreEvent, ExploreTab, ExploreViewModel, FrontierSection, FrontierSeverity, FrontierView,
    GlassCitationOverlay, GlassDiffLine, LivingAtlasView, LivingQueryBlock, LivingQueryStatus,
    MemexTrailView, ResonanceKind, ResonanceMatch, ResonanceView, TensionHotspot, TrailHopItem,
    TrailHopKind, UnboundGoldItem, VaultAtlasBadge, VaultStatus, WeatherEventKind, WeatherMapView,
    WeatherRevisionCell, WhyNotView,
};
use super::{explore_pane, frontier_pane, glass_overlay, resonance_rail, weather_strip};

fn render_digest(
    width: u32,
    height: u32,
    mode: design::ThemeMode,
    element: iced::Element<'_, ExploreEvent>,
) -> String {
    let theme = design::theme(mode);
    let bg = theme.palette().background;
    let mut surface =
        iced_widgets::headless::HeadlessSurface::new(width, height, bg).expect("headless surface");
    let capture = surface.render::<()>(element.map(|_| ()), &theme);
    assert_eq!(capture.width(), width);
    assert_eq!(capture.height(), height);
    let first_pixel = capture.pixel(0, 0).expect("origin pixel");
    let has_ink = (0..height)
        .any(|y| (0..width).any(|x| capture.pixel(x, y).is_some_and(|px| px != first_pixel)));
    assert!(has_ink, "rendered surface must contain visible content");
    capture.blake3()
}

fn assert_both_themes_render_distinctly<'a>(
    width: u32,
    height: u32,
    build: impl Fn() -> iced::Element<'a, ExploreEvent>,
) {
    let dark = render_digest(width, height, design::ThemeMode::Dark, build());
    let light = render_digest(width, height, design::ThemeMode::Light, build());
    assert_ne!(dark, light, "dark and light renders must differ");
}

/// Click across a grid of probe points inside an Iced `UserInterface` to collect
/// real widget events emitted by buttons and custom widgets (such as `TimelineStrip`).
fn collect_pointer_events(
    width: f32,
    height: f32,
    element: iced::Element<'_, ExploreEvent>,
    probe_points: &[(f32, f32)],
) -> Vec<ExploreEvent> {
    let mut renderer = iced::Renderer::new(iced::Font::default(), iced::Pixels(14.0));
    let mut interface = iced_runtime::UserInterface::build(
        element,
        iced::Size::new(width, height),
        iced_runtime::user_interface::Cache::new(),
        &mut renderer,
    );
    let mut clipboard = iced::advanced::clipboard::Null;
    let mut messages = Vec::new();
    for &(x, y) in probe_points {
        let cursor = iced::mouse::Cursor::Available(iced::Point::new(x, y));
        let events = [
            iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                position: iced::Point::new(x, y),
            }),
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
        ];
        let _ = interface.update(
            &events,
            cursor,
            &mut renderer,
            &mut clipboard,
            &mut messages,
        );
    }
    messages
}

fn sample_resonance() -> ResonanceView {
    ResonanceView {
        target_label: "Notes on Hansson Contraction".to_owned(),
        query_input: "contraction".to_owned(),
        vaults: vec![
            VaultAtlasBadge {
                name: "rsi-lab".to_owned(),
                role: "research".to_owned(),
                status: VaultStatus::Online,
                document_count: 148,
                entity_count: 62,
            },
            VaultAtlasBadge {
                name: "x-bookmarks".to_owned(),
                role: "archive".to_owned(),
                status: VaultStatus::Online,
                document_count: 410,
                entity_count: 95,
            },
            VaultAtlasBadge {
                name: "offline-peer".to_owned(),
                role: "mirror".to_owned(),
                status: VaultStatus::Unavailable {
                    reason: "path not mounted".to_owned(),
                },
                document_count: 0,
                entity_count: 0,
            },
        ],
        active_vault_filter: None,
        matches: vec![
            ResonanceMatch {
                vault: "rsi-lab".to_owned(),
                scope: "project:epistemics".to_owned(),
                kind: ResonanceKind::Document,
                record_id: "doc:a1b2c3".to_owned(),
                path: "notes/contraction-benchmarks.adoc".to_owned(),
                title: "Kernel Contraction Benchmarks".to_owned(),
                score_percent: 91,
                reasons: vec![
                    "entity bridge (Hansson Kernel)".to_owned(),
                    "lexical 0.88".to_owned(),
                ],
                shared_entities: vec!["Hansson Kernel".to_owned(), "AGM Belief Base".to_owned()],
                snippet: "Minimal incision functions preserve independent corroboration chains."
                    .to_owned(),
            },
            ResonanceMatch {
                vault: "x-bookmarks".to_owned(),
                scope: "global:inbox".to_owned(),
                kind: ResonanceKind::Assertion,
                record_id: "asrt:998877".to_owned(),
                path: "bookmarks/2026-11-belief-revision.adoc".to_owned(),
                title: "Belief Revision Under Partial Support".to_owned(),
                score_percent: 64,
                reasons: vec!["unlinked mention".to_owned()],
                shared_entities: vec!["AGM Belief Base".to_owned()],
                snippet: "Retraction should highlight surviving alternative justifications."
                    .to_owned(),
            },
        ],
        is_loading: false,
        status_note: Some("Scanned 2 of 3 configured vaults strictly read-only.".to_owned()),
    }
}

fn sample_counterfactual() -> CounterfactualView {
    CounterfactualView {
        target_id: "asrt:root-1".to_owned(),
        target_label: "Sensor calibration held constant across Wave 7".to_owned(),
        target_status: "accepted".to_owned(),
        collapsed: vec![CounterfactualImpact {
            record_id: "asrt:derived-4".to_owned(),
            label: "Latency drop attributed purely to scheduler change".to_owned(),
            kind: "assertion".to_owned(),
            alternative_roots: 0,
            reason: "sole minimal justification depends on target".to_owned(),
        }],
        surviving: vec![CounterfactualImpact {
            record_id: "asrt:derived-7".to_owned(),
            label: "Memory ceiling stayed under 2.4 GiB".to_owned(),
            kind: "assertion".to_owned(),
            alternative_roots: 2,
            reason: "corroborated by independent RSS telemetry".to_owned(),
        }],
        affected_decisions: vec![CounterfactualImpact {
            record_id: "dec:ship-w7".to_owned(),
            label: "Promote Wave 7 scheduler to default".to_owned(),
            kind: "decision".to_owned(),
            alternative_roots: 0,
            reason: "decision rationale cites collapsed assertion asrt:derived-4".to_owned(),
        }],
        contraction_summary:
            "Hansson kernel contraction: 1 assertion collapses, 1 survives, 1 decision affected."
                .to_owned(),
        is_computing: false,
    }
}

fn sample_frontier() -> FrontierView {
    FrontierView {
        vault_label: "mneme-main".to_owned(),
        scope_label: "project:cedar".to_owned(),
        revision_label: "rev-42".to_owned(),
        active_section: FrontierSection::All,
        tensions: vec![
            TensionHotspot {
                record_id: "asrt:root-1".to_owned(),
                label: "Sensor calibration held constant across Wave 7".to_owned(),
                kind: "conflict".to_owned(),
                severity: FrontierSeverity::Critical,
                independent_roots: 1,
                conflict_count: 2,
                detail: "Single root with 2 competing assertions in scope.".to_owned(),
                can_assume_false: true,
            },
            TensionHotspot {
                record_id: "asrt:def-2".to_owned(),
                label: "Cache warm-up completes within 120 ms".to_owned(),
                kind: "open defeater".to_owned(),
                severity: FrontierSeverity::Elevated,
                independent_roots: 1,
                conflict_count: 0,
                detail: "Cold-start benchmark note raises an unresolved defeater.".to_owned(),
                can_assume_false: true,
            },
        ],
        sparks: vec![BridgeSpark {
            id: "spark:memex-1".to_owned(),
            label: "Bitemporal erasure barrier semantics".to_owned(),
            left_vault: "mneme-main".to_owned(),
            left_scope: "project:cedar".to_owned(),
            right_vault: "rsi-lab".to_owned(),
            right_scope: "project:epistemics".to_owned(),
            shared_terms: vec!["erasure".to_owned(), "custody guard".to_owned()],
            confidence_percent: 87,
            severity: FrontierSeverity::Elevated,
        }],
        unbound_gold: vec![UnboundGoldItem {
            record_id: "doc:gold-9".to_owned(),
            title: "Field Notes on Epistemic Debt".to_owned(),
            path: "notes/epistemic-debt.adoc".to_owned(),
            word_count: 1420,
            candidate_entities: 6,
            detail: "Dense committed note with zero :entity-id: bindings or outgoing links."
                .to_owned(),
        }],
        counterfactual: Some(sample_counterfactual()),
        why_not: WhyNotView {
            predicate_input: "corroborated".to_owned(),
            terms_input: "asrt:root-1".to_owned(),
            predicate: "corroborated".to_owned(),
            terms: vec!["asrt:root-1".to_owned()],
            derived: false,
            missing_witnesses: vec!["independent_root(asrt:root-1, ?r2)".to_owned()],
            undefeated_defeaters: vec!["defeater(asrt:root-1, doc:drift-log)".to_owned()],
            blocking_rules: vec![
                "corroborated(A) :- roots(A, N), N >= 2, not defeated(A).".to_owned(),
            ],
            explanation_note: Some("Requires one additional independent source pin.".to_owned()),
            is_computing: false,
        },
        is_why_not_open: true,
        is_loading: false,
        status_note: None,
    }
}

fn sample_living_atlas() -> LivingAtlasView {
    LivingAtlasView {
        note_title: "Cedar Living Atlas".to_owned(),
        scope_label: "project:cedar".to_owned(),
        revision_label: "rev-42".to_owned(),
        blocks: vec![
            LivingQueryBlock {
                id: "q:beliefs".to_owned(),
                title: "Undefeated Accepted Beliefs".to_owned(),
                query_source: "?- accepted_belief(Id, Summary, Roots).".to_owned(),
                columns: vec![
                    "Record".to_owned(),
                    "Summary".to_owned(),
                    "Roots".to_owned(),
                ],
                rows: vec![
                    vec![
                        "asrt:101".to_owned(),
                        "Append-only log preserves exact bytes".to_owned(),
                        "3".to_owned(),
                    ],
                    vec![
                        "asrt:104".to_owned(),
                        "Read-only peer opens never take write lock".to_owned(),
                        "2".to_owned(),
                    ],
                ],
                total_rows: 2,
                status: LivingQueryStatus::Live,
                evaluated_at_revision: "rev-42".to_owned(),
                truncated: false,
            },
            LivingQueryBlock {
                id: "q:conflicts".to_owned(),
                title: "Open Conflicts".to_owned(),
                query_source: "?- open_conflict(A, B, Topic).".to_owned(),
                columns: vec!["Left".to_owned(), "Right".to_owned(), "Topic".to_owned()],
                rows: vec![vec![
                    "asrt:root-1".to_owned(),
                    "asrt:alt-9".to_owned(),
                    "Wave 7 calibration".to_owned(),
                ]],
                total_rows: 5,
                status: LivingQueryStatus::Stale { behind_revs: 2 },
                evaluated_at_revision: "rev-40".to_owned(),
                truncated: true,
            },
            LivingQueryBlock {
                id: "q:bad".to_owned(),
                title: "Draft Predicate Check".to_owned(),
                query_source: "?- unknown_pred(X).".to_owned(),
                columns: Vec::new(),
                rows: Vec::new(),
                total_rows: 0,
                status: LivingQueryStatus::Error {
                    message: "unbound predicate `unknown_pred/1`".to_owned(),
                },
                evaluated_at_revision: "rev-42".to_owned(),
                truncated: false,
            },
        ],
        selected_block_id: Some("q:beliefs".to_owned()),
        show_query_source: true,
        is_previewing: false,
        status_note: Some("Evaluated 3 standing queries with 0 ledger mutations.".to_owned()),
    }
}

fn sample_glass(
    drift_revisions: u64,
    show_diff: bool,
    diff_mode: DiffViewMode,
) -> GlassCitationOverlay {
    let diff_lines = if drift_revisions > 0 {
        vec![
            GlassDiffLine {
                kind: DiffLineKind::Context,
                old_line: Some(14),
                new_line: Some(14),
                text: "== Latency Budget".to_owned(),
            },
            GlassDiffLine {
                kind: DiffLineKind::Removed,
                old_line: Some(15),
                new_line: None,
                text: "The scheduler bounds read latency to 16 ms across every peer vault."
                    .to_owned(),
            },
            GlassDiffLine {
                kind: DiffLineKind::Added,
                old_line: None,
                new_line: Some(15),
                text: "The scheduler bounds read latency to 24 ms across every peer vault."
                    .to_owned(),
            },
        ]
    } else {
        Vec::new()
    };

    GlassCitationOverlay {
        passage_uri: "mneme-passage:project:cedar/doc:42@rev-19#120-218".to_owned(),
        document_id: "doc:42".to_owned(),
        document_title: "Wave 7 Architecture Notes".to_owned(),
        document_path: "notes/wave7-arch.adoc".to_owned(),
        cited_revision: "rev-19".to_owned(),
        current_revision: if drift_revisions > 0 {
            "rev-22".to_owned()
        } else {
            "rev-19".to_owned()
        },
        span_label: "bytes 120..218 · lines 14–17".to_owned(),
        cited_quote: "The scheduler bounds read latency to 16 ms across every peer vault."
            .to_owned(),
        current_excerpt: "The scheduler bounds read latency to 24 ms across every peer vault."
            .to_owned(),
        drift_revisions,
        diff_lines,
        diff_mode,
        show_diff,
    }
}

fn sample_weather() -> WeatherMapView {
    let mut view = WeatherMapView::from_cells(
        "project:cedar".to_owned(),
        vec![
            WeatherRevisionCell {
                sequence: 10,
                revision_short: "a1b2c3d4".to_owned(),
                committed_at: "2026-12-09T14:00Z".to_owned(),
                actor: "alice".to_owned(),
                active_assertions: 4,
                ignited: 3,
                accepted: 0,
                disputed: 0,
                retracted: 0,
                conflict_count: 0,
                highlights: vec!["ignited: Sensor calibration held constant".to_owned()],
            },
            WeatherRevisionCell {
                sequence: 11,
                revision_short: "b2c3d4e5".to_owned(),
                committed_at: "2026-12-09T16:30Z".to_owned(),
                actor: "bob".to_owned(),
                active_assertions: 6,
                ignited: 1,
                accepted: 2,
                disputed: 0,
                retracted: 0,
                conflict_count: 0,
                highlights: vec!["accepted: Memory ceiling stayed under 2.4 GiB".to_owned()],
            },
            WeatherRevisionCell {
                sequence: 12,
                revision_short: "c3d4e5f6".to_owned(),
                committed_at: "2026-12-10T09:15Z".to_owned(),
                actor: "alice".to_owned(),
                active_assertions: 7,
                ignited: 0,
                accepted: 1,
                disputed: 2,
                retracted: 0,
                conflict_count: 2,
                highlights: vec!["disputed: Sensor calibration held constant".to_owned()],
            },
            WeatherRevisionCell {
                sequence: 13,
                revision_short: "d4e5f607".to_owned(),
                committed_at: "2026-12-10T11:40Z".to_owned(),
                actor: "carol".to_owned(),
                active_assertions: 6,
                ignited: 0,
                accepted: 0,
                disputed: 0,
                retracted: 1,
                conflict_count: 1,
                highlights: vec!["retracted: Deprecated Wave 6 assumption".to_owned()],
            },
        ],
    );
    view.select_sequence(12);
    view
}

fn sample_trail() -> MemexTrailView {
    MemexTrailView {
        trail_name: "wave7-audit".to_owned(),
        scope_label: "project:cedar".to_owned(),
        hops: vec![
            TrailHopItem {
                index: 0,
                kind: TrailHopKind::Document,
                vault: "mneme-main".to_owned(),
                target_id: "doc:42".to_owned(),
                label: "Wave 7 Architecture Notes".to_owned(),
                passage_uri: None,
                note: Some("Starting note".to_owned()),
                recorded_at: "17:10Z".to_owned(),
            },
            TrailHopItem {
                index: 1,
                kind: TrailHopKind::Passage,
                vault: "mneme-main".to_owned(),
                target_id: "doc:42".to_owned(),
                label: "Latency Budget Quote".to_owned(),
                passage_uri: Some("mneme-passage:project:cedar/doc:42@rev-19#120-218".to_owned()),
                note: Some("Drifted +3 revs since citation".to_owned()),
                recorded_at: "17:12Z".to_owned(),
            },
            TrailHopItem {
                index: 2,
                kind: TrailHopKind::Counterfactual,
                vault: "mneme-main".to_owned(),
                target_id: "asrt:root-1".to_owned(),
                label: "Assume False: Sensor calibration".to_owned(),
                passage_uri: None,
                note: Some("Collapses Wave 7 ship decision".to_owned()),
                recorded_at: "17:15Z".to_owned(),
            },
        ],
        active_hop_index: Some(1),
        crystallize_question: "Does Wave 7 latency drift invalidate our ship decision?".to_owned(),
        is_crystallizing: false,
        last_crystallized_id: None,
        status_note: None,
    }
}

fn sample_model() -> ExploreViewModel {
    ExploreViewModel {
        active_tab: ExploreTab::Resonance,
        resonance: sample_resonance(),
        frontier: sample_frontier(),
        living_atlas: sample_living_atlas(),
        glass: None,
        weather: sample_weather(),
        trail: sample_trail(),
        status_banner: Some("Read-only exploration active across 2 peer vaults.".to_owned()),
    }
}

#[test]
fn explore_pane_renders_all_five_tabs_in_both_themes() {
    for tab in ExploreTab::ALL {
        let mut model = sample_model();
        model.active_tab = tab;
        assert_both_themes_render_distinctly(960, 720, || explore_pane(&model));
    }
}

#[test]
fn resonance_rail_renders_populated_filtered_and_empty_states() {
    let view = sample_resonance();
    assert_both_themes_render_distinctly(460, 640, || resonance_rail::resonance_rail(&view));

    let mut filtered = view.clone();
    filtered.active_vault_filter = Some("rsi-lab".to_owned());
    let all_digest = render_digest(
        460,
        640,
        design::ThemeMode::Dark,
        resonance_rail::resonance_rail(&view),
    );
    let filtered_digest = render_digest(
        460,
        640,
        design::ThemeMode::Dark,
        resonance_rail::resonance_rail(&filtered),
    );
    assert_ne!(all_digest, filtered_digest);

    let empty = ResonanceView::default();
    assert_both_themes_render_distinctly(460, 420, || resonance_rail::resonance_rail(&empty));
}

#[test]
fn frontier_pane_renders_blast_radius_and_why_not_cards_visibly() {
    let with_cf = sample_frontier();
    let mut without_cf = with_cf.clone();
    without_cf.counterfactual = None;

    assert_both_themes_render_distinctly(780, 760, || frontier_pane::frontier_pane(&with_cf));

    let digest_with_cf = render_digest(
        780,
        760,
        design::ThemeMode::Dark,
        frontier_pane::frontier_pane(&with_cf),
    );
    let digest_without_cf = render_digest(
        780,
        760,
        design::ThemeMode::Dark,
        frontier_pane::frontier_pane(&without_cf),
    );
    assert_ne!(
        digest_with_cf, digest_without_cf,
        "Assume False blast-radius card must change rendered frontier pixels"
    );

    let cf = sample_counterfactual();
    assert_both_themes_render_distinctly(640, 360, || frontier_pane::counterfactual_card(&cf));
}

#[test]
fn glass_citation_portal_renders_drift_pill_diff_modes_and_routes_popover_events() {
    let clean = sample_glass(0, false, DiffViewMode::Unified);
    let drifted_collapsed = sample_glass(3, false, DiffViewMode::Unified);
    let drifted_unified = sample_glass(3, true, DiffViewMode::Unified);
    let drifted_side = sample_glass(3, true, DiffViewMode::SideBySide);

    assert!(!clean.has_drift());
    assert_eq!(clean.drift_pill_label(), "pinned · exact match");
    assert!(drifted_collapsed.has_drift());
    assert_eq!(
        drifted_collapsed.drift_pill_label(),
        "drifted +3 revs · diff"
    );

    let d_clean = render_digest(
        760,
        520,
        design::ThemeMode::Dark,
        glass_overlay::glass_citation_card(&clean),
    );
    let d_collapsed = render_digest(
        760,
        520,
        design::ThemeMode::Dark,
        glass_overlay::glass_citation_card(&drifted_collapsed),
    );
    let d_unified = render_digest(
        760,
        520,
        design::ThemeMode::Dark,
        glass_overlay::glass_citation_card(&drifted_unified),
    );
    let d_side = render_digest(
        760,
        520,
        design::ThemeMode::Dark,
        glass_overlay::glass_citation_card(&drifted_side),
    );

    assert_ne!(d_clean, d_collapsed);
    assert_ne!(d_collapsed, d_unified);
    assert_ne!(d_unified, d_side);

    // Probe header row of the upstream `glass_card_themed` popover to hit both
    // the secondary diff toggle and the dismiss (`x`) button.
    let mut header_probes = Vec::new();
    for x_step in 25..38 {
        header_probes.push(((x_step as f32) * 20.0, 22.0));
    }
    let emitted = collect_pointer_events(
        760.0,
        520.0,
        glass_overlay::glass_citation_card(&drifted_collapsed),
        &header_probes,
    );
    assert!(
        emitted.contains(&ExploreEvent::GlassToggleDiff),
        "popover toggle must emit GlassToggleDiff; got {emitted:?}"
    );
    assert!(
        emitted.contains(&ExploreEvent::GlassClose),
        "popover close must emit GlassClose; got {emitted:?}"
    );

    let mut modal_model = sample_model();
    modal_model.glass = Some(drifted_side);
    assert_both_themes_render_distinctly(960, 720, || explore_pane(&modal_model));
}

#[test]
fn weather_strip_renders_upstream_timeline_markers_and_emits_scrub_events() {
    let weather = sample_weather();
    let projected = weather.to_timeline_strip();
    assert_eq!(projected.len(), 4);
    assert_eq!(projected.selected_index(), Some(2));
    assert_eq!(
        weather.cells[0].dominant_event(),
        Some(WeatherEventKind::Ignited)
    );
    assert_eq!(
        weather.cells[1].dominant_event(),
        Some(WeatherEventKind::Accepted)
    );
    assert_eq!(
        weather.cells[2].dominant_event(),
        Some(WeatherEventKind::Disputed)
    );
    assert_eq!(
        weather.cells[3].dominant_event(),
        Some(WeatherEventKind::Retracted)
    );

    assert_both_themes_render_distinctly(760, 160, || weather_strip::weather_strip(&weather));

    let mut other_selection = weather.clone();
    other_selection.select_sequence(10);
    let first_digest = render_digest(
        760,
        160,
        design::ThemeMode::Light,
        weather_strip::weather_strip(&weather),
    );
    let second_digest = render_digest(
        760,
        160,
        design::ThemeMode::Light,
        weather_strip::weather_strip(&other_selection),
    );
    assert_ne!(first_digest, second_digest);

    // Click across the upstream `iced_widgets::timeline_strip::strip_themed` widget band.
    let mut probes = Vec::new();
    for y in [46.0_f32, 56.0, 66.0] {
        for x in [80.0_f32, 260.0, 480.0, 680.0] {
            probes.push((x, y));
        }
    }
    let emitted = collect_pointer_events(
        760.0,
        140.0,
        weather_strip::weather_strip(&weather),
        &probes,
    );
    assert!(
        emitted.contains(&ExploreEvent::WeatherScrubSequence(10)),
        "clicking first slot must emit sequence 10; got {emitted:?}"
    );
    assert!(
        emitted.contains(&ExploreEvent::WeatherScrubSequence(13)),
        "clicking last slot must emit sequence 13; got {emitted:?}"
    );

    let empty = WeatherMapView::default();
    assert_both_themes_render_distinctly(760, 140, || weather_strip::weather_strip(&empty));
}

#[test]
fn trail_ribbon_uses_upstream_breadcrumb_and_emits_crystallize_event() {
    let trail = sample_trail();
    assert_eq!(trail.to_breadcrumb_trail().len(), 3);
    assert_eq!(trail.passage_count(), 1);
    assert!(trail.can_crystallize());

    assert_both_themes_render_distinctly(820, 64, || weather_strip::trail_ribbon(&trail));

    let mut probes = Vec::new();
    for step in 0..40 {
        let x = 20.0 + (step as f32) * 20.0;
        probes.push((x, 22.0));
    }
    let emitted = collect_pointer_events(820.0, 48.0, weather_strip::trail_ribbon(&trail), &probes);

    assert!(
        emitted.contains(&ExploreEvent::TrailCrystallize),
        "clicking Crystallize Trail button must emit ExploreEvent::TrailCrystallize; got {emitted:?}"
    );
    assert!(
        emitted
            .iter()
            .any(|event| matches!(event, ExploreEvent::TrailJumpHop(_))),
        "clicking hop breadcrumbs must emit ExploreEvent::TrailJumpHop; got {emitted:?}"
    );
}

#[test]
fn local_event_state_machine_routes_all_seven_surfaces_cleanly() {
    let mut model = sample_model();

    assert!(model.apply_local_event(&ExploreEvent::SelectTab(ExploreTab::Frontier)));
    assert_eq!(model.active_tab, ExploreTab::Frontier);

    assert!(model.apply_local_event(&ExploreEvent::ResonanceQueryChanged("epistemic".to_owned())));
    assert_eq!(model.resonance.query_input, "epistemic");
    assert!(
        model.apply_local_event(&ExploreEvent::ResonanceFilterVault(Some(
            "rsi-lab".to_owned()
        )))
    );
    assert_eq!(
        model.resonance.active_vault_filter.as_deref(),
        Some("rsi-lab")
    );

    assert!(
        model.apply_local_event(&ExploreEvent::FrontierSelectSection(
            FrontierSection::Tensions
        ))
    );
    assert_eq!(model.frontier.active_section, FrontierSection::Tensions);
    assert!(model.apply_local_event(&ExploreEvent::DismissCounterfactual));
    assert!(model.frontier.counterfactual.is_none());
    assert!(model.apply_local_event(&ExploreEvent::ToggleWhyNot));
    assert!(!model.frontier.is_why_not_open);

    assert!(model.apply_local_event(&ExploreEvent::LivingSelectBlock("q:conflicts".to_owned())));
    assert_eq!(
        model.living_atlas.selected_block_id.as_deref(),
        Some("q:conflicts")
    );
    assert!(model.apply_local_event(&ExploreEvent::LivingToggleQuerySource));
    assert!(!model.living_atlas.show_query_source);

    model.glass = Some(sample_glass(3, false, DiffViewMode::Unified));
    assert!(model.apply_local_event(&ExploreEvent::GlassToggleDiff));
    assert!(model.glass.as_ref().expect("glass open").show_diff);
    assert!(model.apply_local_event(&ExploreEvent::GlassSetDiffMode(DiffViewMode::SideBySide)));
    assert_eq!(
        model.glass.as_ref().expect("glass open").diff_mode,
        DiffViewMode::SideBySide
    );
    assert!(model.apply_local_event(&ExploreEvent::GlassClose));
    assert!(model.glass.is_none());

    assert!(model.apply_local_event(&ExploreEvent::WeatherStepEarlier));
    assert_eq!(model.weather.selected_sequence, Some(11));
    assert_eq!(model.weather.to_timeline_strip().selected_index(), Some(1));
    assert!(model.apply_local_event(&ExploreEvent::WeatherStepLater));
    assert_eq!(model.weather.selected_sequence, Some(12));
    assert_eq!(model.weather.to_timeline_strip().selected_index(), Some(2));
    assert!(model.apply_local_event(&ExploreEvent::WeatherJumpLive));
    assert_eq!(model.weather.selected_sequence, Some(13));
    assert_eq!(model.weather.to_timeline_strip().selected_index(), Some(3));

    assert!(model.apply_local_event(&ExploreEvent::TrailJumpHop(2)));
    assert_eq!(model.trail.active_hop_index, Some(2));
    assert_eq!(model.trail.to_breadcrumb_trail().active_index(), Some(2));
    assert!(model.apply_local_event(&ExploreEvent::TrailQuestionChanged(
        "Updated question".to_owned()
    )));
    assert_eq!(model.trail.crystallize_question, "Updated question");

    // Workspace-side commands return false from `apply_local_event` so the
    // coordinator handler knows to dispatch an async/workspace read or write.
    assert!(!model.apply_local_event(&ExploreEvent::TrailCrystallize));
    assert!(!model.apply_local_event(&ExploreEvent::AssumeFalse("asrt:root-1".to_owned())));
}

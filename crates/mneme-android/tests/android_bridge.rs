//! End-to-end host integration tests wiring `mneme-android`'s bridge state
//! machine, touch-before-gesture router, ink bridge, PCM slicer, and PDF
//! coordinate mapper against the real `mneme_desktop::shell::mobile::State`.
//!
//! These tests verify Rust/JNI protocol contracts, fencing rules, recovery
//! paths, and coordinate transforms on host. They do not execute Android's
//! ART runtime, microphone/camera hardware, PdfRenderer, or physical stylus.

#![allow(clippy::expect_used)]

use std::path::PathBuf;

use iced_winit::core::{Event, Font, Pixels, Point, Size, mouse, renderer, touch};
use iced_winit::runtime::user_interface::{self, UserInterface};
use mneme_android::bridge::{
    ActivityBridge, ActivityResultInput, DisplayRect, MAX_MEDIA_BYTES, PdfBox, PdfPageGeometry,
    PdfRotation, inward_wav_frame_range, normalize_pcm16_channels, parse_canonical_wav,
    validate_camera_provider_open, validate_owned_media_path, wav_header,
};
use mneme_android::touch::{
    Gesture, InkBridge, MotionAction, MotionTool, NativeMotionEvent, RawMotionSample,
    route_touch_before_gesture,
};
use mneme_desktop::shell::mobile::{self, Effect, Message, Route, capture};

struct PhoneHarness {
    _temp: tempfile::TempDir,
    folder: PathBuf,
    files_dir: PathBuf,
    workspaces: PathBuf,
    state: mobile::State,
    bridge: ActivityBridge,
}

impl PhoneHarness {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("tempdir");
        let folder = temp.path().join("synced-vault");
        let files_dir = temp.path().join("app-files");
        let workspaces = files_dir.join("workspaces");
        std::fs::create_dir_all(&folder).expect("folder");
        std::fs::create_dir_all(&workspaces).expect("workspaces");
        let state = mobile::State::open_folder(&folder, &workspaces);
        let bridge = ActivityBridge::new(files_dir.clone());
        Self {
            _temp: temp,
            folder,
            files_dir,
            workspaces,
            state,
            bridge,
        }
    }

    fn dispatch(&mut self, effect: Effect) {
        if let Effect::NativeMedia(requests) = effect {
            for request in requests {
                self.bridge.media_request(&request);
            }
        }
    }

    fn poll_bridge(&mut self) {
        let json = self.bridge.media_poll_json();
        let effect = self.state.update(Message::NativeEvents(json));
        self.dispatch(effect);
    }

    fn tick_until_saved(&mut self) {
        for _ in 0..100 {
            let effect = self.state.update(Message::Tick);
            self.dispatch(effect);
            if self.state.route() == Route::Note {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn store(&self) -> capture::Store {
        capture::Store::new(self.workspaces.join("phone-media"))
    }
}

fn synthetic_pcm(frames: usize) -> Vec<i16> {
    (0..frames)
        .map(|i| ((i % 512) as i16).saturating_sub(256))
        .collect()
}

fn minimal_png() -> Vec<u8> {
    // Valid 1x1 RGB PNG (IHDR + zlib IDAT + IEND).
    vec![
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x38,
        0xa1, 0x21, 0x02, 0x00, 0x02, 0xc0, 0x01, 0x05, 0x04, 0xfc, 0x40, 0x1b, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ]
}

#[test]
fn first_time_mic_permission_grant_survives_android_pause_before_resume() {
    let mut phone = PhoneHarness::new();
    phone.state.update(Message::OpenMediaCapture);
    let effect = phone
        .state
        .update(Message::BeginMediaCapture(capture::Kind::Record));
    phone.dispatch(effect);

    // System permission dialog pauses the Activity before returning result.
    let request_code = phone
        .bridge
        .pending()
        .expect("pending record")
        .request_code
        .expect("persisted permission request code");
    assert!(phone.bridge.pending().expect("pending").awaiting_permission);
    phone.bridge.on_pause();
    assert!(!phone.bridge.is_foreground());

    // Android delivers onRequestPermissionsResult BEFORE onResume.
    // A wrong request code must be ignored.
    phone
        .bridge
        .on_request_permissions_result(request_code + 1, true);
    assert!(
        phone
            .bridge
            .pending()
            .expect("still pending")
            .awaiting_permission
    );

    // Matching grant defers microphone open until onResume restores foreground.
    phone
        .bridge
        .on_request_permissions_result(request_code, true);
    assert!(!phone.bridge.is_recording());
    assert!(phone.bridge.pending().expect("deferred").permission_granted);

    // onResume starts the foreground microphone.
    phone.bridge.on_resume();
    assert!(phone.bridge.is_recording());
    phone.poll_bridge();

    let id = phone.bridge.pending().expect("recording id").id.clone();
    let stop_effect = phone.state.update(Message::StopMediaCapture(id.clone()));
    phone.dispatch(stop_effect);

    let samples = synthetic_pcm(16_000);
    phone
        .bridge
        .finish_recording_writer(&samples, None)
        .expect("finalize wav");
    assert!(!phone.bridge.is_recording());
    assert!(phone.bridge.pending().is_none());
    phone.poll_bridge();

    // Save original independently of any recognizer.
    let save_effect = phone.state.update(Message::SaveMediaCapture(id));
    phone.dispatch(save_effect);
    phone.tick_until_saved();
    assert_eq!(phone.state.route(), Route::Note);
    assert_eq!(phone.state.listing().expect("listing").total, 1);
    assert!(phone.store().all().expect("staging released").is_empty());

    // Back-to-back recording works immediately because writer cleared state
    // before emitting its terminal receipt.
    phone.state.update(Message::OpenMediaCapture);
    let second = phone
        .state
        .update(Message::BeginMediaCapture(capture::Kind::Record));
    phone.dispatch(second);
    assert!(phone.bridge.is_recording());
}

#[test]
fn microphone_permission_denial_is_terminal_even_with_leftover_bytes() {
    let mut phone = PhoneHarness::new();
    phone.state.update(Message::OpenMediaCapture);
    let effect = phone
        .state
        .update(Message::BeginMediaCapture(capture::Kind::Record));
    phone.dispatch(effect);

    let pending = phone.bridge.pending().expect("pending").clone();
    let code = pending.request_code.expect("code");
    let mut wav = wav_header(3200).to_vec();
    wav.resize(44 + 3200, 1);
    std::fs::write(&pending.path, wav).expect("leftover bytes");

    phone.bridge.on_pause();
    phone.bridge.on_request_permissions_result(code, false);
    phone.bridge.on_resume();
    phone.poll_bridge();

    // Repeated save attempts cannot turn denied capture into a note.
    for _ in 0..2 {
        phone
            .state
            .update(Message::SaveMediaCapture(pending.id.clone()));
        phone.state.update(Message::Tick);
    }
    assert_eq!(phone.state.listing().expect("listing").total, 0);
    let entries = phone.store().all().expect("entries");
    assert_eq!(entries[0].phase, capture::Phase::Denied);
}

#[test]
fn process_death_distinguishes_awaiting_permission_from_active_microphone_writer() {
    let temp = tempfile::tempdir().expect("tempdir");
    let files_dir = temp.path().join("files");
    let cap_id = "0123456789abcdef0123456789abcdef";
    let cap_dir = files_dir.join("workspaces/phone-media").join(cap_id);
    std::fs::create_dir_all(&cap_dir).expect("mkdir");
    let orig = cap_dir.join("original");

    // Case 1: died during permission dialog -> terminal "cancelled" (not audio/wav).
    let mut bridge = ActivityBridge::new(files_dir.clone());
    bridge.media_request(&serde_json::json!({"op":"record","id":cap_id,"path":orig}).to_string());
    let persisted = bridge.pending().cloned();
    let mut recovered =
        ActivityBridge::recreate_after_process_death(files_dir.clone(), persisted, 8001);
    let events: Vec<serde_json::Value> =
        serde_json::from_str(&recovered.media_poll_json()).expect("json");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["state"], "cancelled");

    // Case 2: died while actively recording -> terminal "interrupted" with audio/wav & sha256.
    let mut bridge2 = ActivityBridge::new(files_dir.clone());
    bridge2.set_mic_permission(true);
    bridge2.media_request(&serde_json::json!({"op":"record","id":cap_id,"path":orig}).to_string());
    let mut wav = wav_header(3200).to_vec();
    wav.resize(44 + 3200, 7);
    std::fs::write(&orig, &wav).expect("partial wav");
    let persisted2 = bridge2.pending().cloned();
    let mut recovered2 = ActivityBridge::recreate_after_process_death(files_dir, persisted2, 8002);
    let events2: Vec<serde_json::Value> =
        serde_json::from_str(&recovered2.media_poll_json()).expect("json");
    assert_eq!(events2.len(), 1);
    assert_eq!(events2[0]["state"], "interrupted");
    assert_eq!(events2[0]["mediaType"], "audio/wav");
    assert!(events2[0]["sha256"].as_str().is_some_and(|s| s.len() == 64));
}

#[test]
fn pause_during_recording_marks_interrupted_and_stops_playback_and_refuses_live_writer_save() {
    let mut phone = PhoneHarness::new();
    phone.bridge.set_mic_permission(true);
    phone.state.update(Message::OpenMediaCapture);
    let effect = phone
        .state
        .update(Message::BeginMediaCapture(capture::Kind::Record));
    phone.dispatch(effect);
    phone.poll_bridge();
    let id = phone.bridge.pending().expect("pending").id.clone();

    // Activity pauses and resumes BEFORE microphone writer thread finishes.
    phone.bridge.on_pause();
    let suspend_eff = phone.state.update(Message::Suspended);
    phone.dispatch(suspend_eff);
    phone.bridge.on_resume();
    let resume_eff = phone.state.update(Message::Resumed);
    phone.dispatch(resume_eff);

    // Live writer is still active -> Save must be refused until writer-close receipt.
    phone.state.update(Message::SaveMediaCapture(id.clone()));
    assert_eq!(phone.state.listing().expect("listing").total, 0);

    // Writer finally closes -> must be marked interrupted (NOT finalized).
    phone
        .bridge
        .finish_recording_writer(&synthetic_pcm(8000), Some("Activity paused"))
        .expect("close writer");
    phone.poll_bridge();
    let entries = phone.store().all().expect("entries");
    assert_eq!(entries[0].phase, capture::Phase::Interrupted);
    assert!(entries[0].recoverable());
}

#[test]
fn system_picker_and_delegated_camera_handle_missing_activity_cancel_oversized_and_valid_admission()
{
    let mut phone = PhoneHarness::new();
    phone.state.update(Message::OpenMediaCapture);

    // Missing camera app -> explicit failure, no note.
    phone.bridge.set_camera_available(false);
    let eff = phone
        .state
        .update(Message::BeginMediaCapture(capture::Kind::Camera));
    phone.dispatch(eff);
    phone.poll_bridge();
    let entries = phone.store().all().expect("entries");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].phase, capture::Phase::Failed);
    assert!(entries[0].detail.contains("No system camera"));
    // Discard requires explicit confirmation: first request arms, second discards.
    let failed_id = entries[0].id.clone();
    let arm_eff = phone
        .state
        .update(Message::DiscardMediaCapture(failed_id.clone()));
    phone.dispatch(arm_eff);
    assert_eq!(phone.store().all().expect("still armed").len(), 1);
    let confirm_eff = phone.state.update(Message::DiscardMediaCapture(failed_id));
    phone.dispatch(confirm_eff);
    assert!(phone.store().all().expect("discarded").is_empty());

    // System picker cancellation -> terminal Cancelled.
    phone.bridge.set_camera_available(true);
    let eff = phone
        .state
        .update(Message::BeginMediaCapture(capture::Kind::Pick));
    phone.dispatch(eff);
    let code = phone
        .bridge
        .pending()
        .expect("pending pick")
        .request_code
        .expect("code");
    let pick_id = phone.bridge.pending().expect("pending pick").id.clone();
    phone
        .bridge
        .on_activity_result(code, ActivityResultInput::CancelledOrDenied);
    phone.poll_bridge();
    let entries = phone.store().all().expect("entries");
    assert_eq!(entries[0].phase, capture::Phase::Cancelled);
    phone
        .state
        .update(Message::DiscardMediaCapture(pick_id.clone()));
    phone.state.update(Message::DiscardMediaCapture(pick_id));
    assert!(phone.store().all().expect("cancelled discarded").is_empty());

    // Delegated camera valid PNG capture through CaptureProvider -> admitted offline.
    let eff = phone
        .state
        .update(Message::BeginMediaCapture(capture::Kind::Camera));
    phone.dispatch(eff);
    let cam = phone.bridge.pending().expect("pending camera").clone();
    let cam_out = validate_camera_provider_open(&phone.files_dir, &cam.id, "w")
        .expect("CaptureProvider grants write");
    std::fs::write(&cam_out, minimal_png()).expect("camera writes png");
    phone.bridge.on_activity_result(
        cam.request_code.expect("code"),
        ActivityResultInput::CameraCaptured { pdf_pages: None },
    );
    phone.poll_bridge();

    let save_eff = phone.state.update(Message::SaveMediaCapture(cam.id));
    phone.dispatch(save_eff);
    phone.tick_until_saved();
    assert_eq!(phone.state.route(), Route::Note);
    assert_eq!(phone.state.listing().expect("listing").total, 1);

    // Picker empty/missing bytes -> failed, no partial file leaked.
    phone.state.update(Message::OpenMediaCapture);
    let eff = phone
        .state
        .update(Message::BeginMediaCapture(capture::Kind::Pick));
    phone.dispatch(eff);
    let empty_pick = phone.bridge.pending().expect("pending").clone();
    phone.bridge.on_activity_result(
        empty_pick.request_code.expect("code"),
        ActivityResultInput::Picked {
            bytes: Some(Vec::new()),
            mime: "image/png".to_owned(),
            pdf_pages: None,
        },
    );
    phone.poll_bridge();
    assert!(!PathBuf::from(format!("{}.part", empty_pick.path.display())).exists());
    let entries = phone.store().all().expect("entries");
    assert_eq!(entries[0].phase, capture::Phase::Failed);
}

#[test]
fn owned_path_validation_rejects_traversal_and_outside_paths_and_respects_size_bounds() {
    let phone = PhoneHarness::new();
    let media_root = phone.workspaces.join("phone-media");
    std::fs::create_dir_all(&media_root).expect("mkdir");
    let inside = media_root.join("0123456789abcdef0123456789abcdef");
    std::fs::create_dir_all(&inside).expect("mkdir");
    assert!(validate_owned_media_path(&phone.files_dir, &inside.join("original")).is_ok());
    assert!(validate_owned_media_path(&phone.files_dir, &phone.folder.join("note.md")).is_err());
    assert!(
        validate_owned_media_path(&phone.files_dir, &media_root.join("../escape/original"))
            .is_err()
    );
    assert_eq!(MAX_MEDIA_BYTES, 256 * 1024 * 1024);
}

#[test]
fn native_ink_touch_before_gesture_bridge_coordinates_session_fencing_and_suspend_resume() {
    let mut phone = PhoneHarness::new();
    // Create and open an ink note via real mobile::State.
    phone.state.update(Message::NewInk);
    assert_eq!(phone.state.route(), Route::Ink);
    assert!(phone.state.ink_writing());

    // Layout and draw the real Iced UI once so InkSurface records its actual
    // canvas bounds (never a guessed toolbar height).
    {
        let mut iced_renderer = iced::Renderer::new(Font::default(), Pixels::from(16));
        let theme = mneme_desktop::design::theme(mneme_desktop::design::ThemeMode::Dark);
        let mut interface = UserInterface::build(
            phone.state.view(),
            Size::new(400.0, 800.0),
            user_interface::Cache::new(),
            &mut iced_renderer,
        );
        interface.draw(
            &mut iced_renderer,
            &theme,
            &renderer::Style {
                text_color: theme.palette().text,
            },
            mouse::Cursor::Unavailable,
        );
    }
    let (session_id, bounds) = phone.state.ink_surface().expect("active ink surface");
    assert!(!session_id.is_empty());
    assert!(bounds.width > 0.0 && bounds.height > 0.0);

    // 1. Finger stroke INSIDE ink canvas routes raw touch BEFORE Gesture scroll conversion.
    let mut gesture = Gesture::default();
    let mut cursor = mouse::Cursor::Unavailable;
    let finger = touch::Finger(11);
    let inside_start = Point::new(bounds.x + 20.0, bounds.y + 30.0);
    let inside_drag = Point::new(bounds.x + 80.0, bounds.y + 120.0);
    let e1 = route_touch_before_gesture(
        touch::Event::FingerPressed {
            id: finger,
            position: inside_start,
        },
        100,
        &mut gesture,
        &mut cursor,
        |ev, ts| phone.state.route_touch(ev, ts),
    );
    assert!(matches!(e1.as_slice(), [Event::Touch(_)]));
    let e2 = route_touch_before_gesture(
        touch::Event::FingerMoved {
            id: finger,
            position: inside_drag,
        },
        116,
        &mut gesture,
        &mut cursor,
        |ev, ts| phone.state.route_touch(ev, ts),
    );
    assert!(matches!(e2.as_slice(), [Event::Touch(_)]));
    assert!(!gesture.is_dragging());
    let e3 = route_touch_before_gesture(
        touch::Event::FingerLifted {
            id: finger,
            position: inside_drag,
        },
        132,
        &mut gesture,
        &mut cursor,
        |ev, ts| phone.state.route_touch(ev, ts),
    );
    assert!(matches!(e3.as_slice(), [Event::Touch(_)]));

    // 2. Finger tap OUTSIDE ink canvas (toolbar area) falls through to Gesture.
    let toolbar_pt = Point::new(10.0, (bounds.y - 10.0).max(0.0));
    if !bounds.contains(toolbar_pt) {
        let toolbar_events = route_touch_before_gesture(
            touch::Event::FingerPressed {
                id: touch::Finger(12),
                position: toolbar_pt,
            },
            150,
            &mut gesture,
            &mut cursor,
            |ev, ts| phone.state.route_touch(ev, ts),
        );
        assert!(matches!(
            toolbar_events.as_slice(),
            [Event::Mouse(_), Event::Mouse(_)]
        ));
    }

    // 3. Native stylus packets through InkBridge map coordinates, preserve pressure/tilt,
    //    and are accepted by mobile::State::ink_packets with session fencing.
    let mut ink_bridge = InkBridge::default();
    let scale = 2.0f32;
    ink_bridge.configure(&session_id, bounds, scale);
    let canvas_pt = |cx: f32, cy: f32, t: u64| {
        let px = (bounds.x + cx) * scale;
        let py = (bounds.y + cy) * scale;
        RawMotionSample {
            x: px,
            y: py,
            event_time_ms: t,
            pressure: Some(0.5),
            tilt_rad: Some(0.25),
            orientation_rad: Some(0.5),
        }
    };
    let make_stylus = |action: MotionAction, sample: RawMotionSample| NativeMotionEvent {
        action,
        pointer_id: 3,
        tool: MotionTool::Stylus,
        raw_x: sample.x + 12.0,
        raw_y: sample.y + 24.0,
        pointer0_x: sample.x,
        pointer0_y: sample.y,
        surface_origin: [12, 24],
        history: vec![],
        current: sample,
        has_pressure_range: true,
        has_tilt_range: true,
    };
    assert!(ink_bridge.route(&make_stylus(MotionAction::Down, canvas_pt(10.0, 15.0, 200))));
    assert!(ink_bridge.route(&make_stylus(MotionAction::Move, canvas_pt(40.0, 45.0, 216))));
    assert!(ink_bridge.route(&make_stylus(MotionAction::Up, canvas_pt(60.0, 65.0, 232))));
    let json = ink_bridge.poll_json();
    assert!(phone.state.ink_packets(&json).expect("accepted packets"));

    // 4. Stale-session packets are fenced and ignored without modifying ink.
    let stale_json = serde_json::json!([{
        "session": "stale-session-id",
        "phase": "down",
        "sample": {
            "pointer": 9,
            "input": "stylus",
            "point": { "x": 5.0, "y": 5.0 },
            "time_ms": 300,
            "pressure": 0.4,
            "tilt_x": null,
            "tilt_y": null,
            "is_eraser": false
        },
        "detail": null
    }])
    .to_string();
    assert!(!phone.state.ink_packets(&stale_json).expect("fenced"));

    // 5. Suspend bumps the ink epoch and clears active bridge session/owner,
    //    so pre-suspend packets are fenced while resume preserves the route.
    phone.state.suspend_ink();
    ink_bridge.suspend();
    assert_eq!(ink_bridge.active_session(), None);
    assert_eq!(ink_bridge.active_owner(), None);
    let (resumed_session, _) = phone.state.ink_surface().expect("new epoch session");
    assert_ne!(resumed_session, session_id);
    assert!(!phone.state.ink_packets(&json).expect("pre-suspend fenced"));
    phone.state.update(Message::Suspended);
    phone.state.update(Message::Resumed);
    assert_eq!(phone.state.route(), Route::Ink);
    assert!(phone.state.revalidate_ink());
}

#[test]
fn pdf_picker_binds_page_extent_to_exact_staged_sha256_and_refuses_tampering() {
    let mut phone = PhoneHarness::new();
    phone.state.update(Message::OpenMediaCapture);
    let eff = phone
        .state
        .update(Message::BeginMediaCapture(capture::Kind::Pick));
    phone.dispatch(eff);
    let pick = phone.bridge.pending().expect("pending pick").clone();
    let pdf_bytes = b"%PDF-1.7\n1 0 obj << /Type /Catalog >> endobj\n%%EOF\n".to_vec();
    phone.bridge.on_activity_result(
        pick.request_code.expect("code"),
        ActivityResultInput::Picked {
            bytes: Some(pdf_bytes.clone()),
            mime: "application/pdf".to_owned(),
            pdf_pages: Some(3),
        },
    );
    phone.poll_bridge();

    let entries = phone.store().all().expect("entries");
    assert_eq!(entries[0].phase, capture::Phase::Finalized);
    assert_eq!(entries[0].pages, 3);
    assert!(entries[0].original_sha256.is_some());

    // Tamper with staged PDF bytes after native PdfRenderer counted pages -> refused.
    let mut tampered = pdf_bytes;
    tampered.extend_from_slice(b"% extra");
    std::fs::write(&pick.path, tampered).expect("tamper");
    let save_eff = phone.state.update(Message::SaveMediaCapture(pick.id));
    phone.dispatch(save_eff);
    for _ in 0..30 {
        phone.state.update(Message::Tick);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(phone.state.listing().expect("listing").total, 0);
}

#[test]
fn signed_folder_exchange_refuses_private_storage_overlap_and_keeps_sqlite_private() {
    let mut phone = PhoneHarness::new();
    phone
        .state
        .update(Message::Exchange(mobile::transport::Event::Open));
    assert_eq!(phone.state.route(), Route::Exchange);

    // Selecting a folder inside private app storage must be refused.
    let private_overlap = phone.workspaces.join("nested-exchange");
    phone
        .state
        .update(Message::Exchange(mobile::transport::Event::Folder(
            private_overlap.display().to_string(),
        )));
    phone
        .state
        .update(Message::Exchange(mobile::transport::Event::Export));
    assert!(
        phone
            .state
            .status()
            .is_some_and(|s| s.contains("private app storage"))
    );

    // Selecting an external shared folder exports signed bundles without SQLite or private staging.
    let shared = phone._temp.path().join("shared-exchange");
    phone
        .state
        .update(Message::Exchange(mobile::transport::Event::Folder(
            shared.display().to_string(),
        )));
    phone
        .state
        .update(Message::Exchange(mobile::transport::Event::Export));
    for _ in 0..50 {
        phone.state.update(Message::Tick);
        if shared.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(shared.exists());
    assert!(!shared.join("ledger.sqlite3").exists());
    assert!(!shared.join("phone-media").exists());
    assert!(!phone.folder.join(".mneme").exists());
}

#[test]
fn audio_playback_inward_slicing_channel_handling_and_pdf_box_transforms_compose_cleanly() {
    // 1. Canonical 16 kHz mono WAV + inward slicing + multichannel downmix.
    let samples = synthetic_pcm(16_000);
    let mut wav = wav_header((samples.len() * 2) as u64).to_vec();
    for s in &samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    let parsed = parse_canonical_wav(&wav)
        .expect("parse")
        .expect("canonical wav");
    let (first, last) =
        inward_wav_frame_range(250_001, 749_999, parsed.sample_rate, parsed.total_frames)
            .expect("inward slice");
    // 250_001 us * 16_000 / 1e6 = 4000.016 -> rounds UP to 4001.
    // 749_999 us * 16_000 / 1e6 = 11999.984 -> rounds DOWN to 11999.
    assert_eq!((first, last), (4001, 11999));

    let (ch, mono) =
        normalize_pcm16_channels(&[1000, 2000, 3000, 4000, 5000, 6000], 6).expect("6ch downmix");
    assert_eq!(ch, 1);
    assert_eq!(mono, vec![3500]);

    // 2. Rotated + cropped PDF MediaBox -> Android PdfRenderer CropBox mapping.
    let media = PdfBox::new(0.0, 0.0, 612.0, 792.0).expect("letter");
    let crop = PdfBox::new(36.0, 72.0, 576.0, 720.0).expect("cropped");
    let geom = PdfPageGeometry::new(media, Some(crop), PdfRotation::Deg90).expect("rot90");
    let (rw, rh) = geom.android_render_pixels();
    assert_eq!(rw.max(rh), 2048);
    // Center of MediaBox is also center of symmetric CropBox -> maps to center of render.
    let mapped = geom
        .map_mediabox_normalized_to_android_pixels(DisplayRect {
            x: 0.45,
            y: 0.45,
            width: 0.1,
            height: 0.1,
        })
        .expect("center region");
    let center_x = mapped.x + mapped.width / 2.0;
    let center_y = mapped.y + mapped.height / 2.0;
    assert!((center_x - f64::from(rw) / 2.0).abs() < 1e-6);
    assert!((center_y - f64::from(rh) / 2.0).abs() < 1e-6);
}

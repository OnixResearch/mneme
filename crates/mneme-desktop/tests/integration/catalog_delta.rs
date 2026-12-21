//! The vault keeps the note index it served last and updates it from the
//! records later commits changed: an unchanged revision reuses it, note
//! commits read only the notes they touched, and a forget or a missing cache
//! reads every note again. After every commit the served index equals a full
//! build of a fresh catalog read, and a refused read fails with the error a
//! fresh read fails with, including over seeded random histories of a real
//! workspace with competing recognized texts, chosen alternatives and moved
//! segments. A workspace whose restore is pending serves nothing, not even
//! the cached index.

use mneme_desktop::notes::IndexRefresh;

type Fallible<T> = Result<T, Box<dyn std::error::Error>>;
type Outcome = Fallible<()>;

fn scope() -> Fallible<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        "cedar",
    )?)
}

fn config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    )
}

fn workspace() -> Fallible<tempfile::TempDir> {
    let temp = tempfile::tempdir()?;
    mneme_store::Workspace::create(temp.path(), config())?;
    Ok(temp)
}

fn vault(root: &std::path::Path, scope: mneme_core::ScopeId) -> mneme_desktop::notes::Vault {
    mneme_desktop::notes::Vault::open(root, "ui-test", scope)
}

/// Refresh the vault's index and check it against a fresh catalog read at
/// the same revision: a full build of it when it succeeds, its error when it
/// fails.
fn compare(
    vault: &mneme_desktop::notes::Vault,
) -> Fallible<Result<(mneme_notes::vault::NoteIndex, IndexRefresh), String>> {
    let warm = vault.refresh_index();
    let cold = vault.catalog().map(mneme_notes::vault::NoteIndex::build);
    match (warm, cold) {
        (Ok((index, refresh)), Ok(rebuilt)) => {
            assert!(
                index == rebuilt,
                "{refresh:?} served an index that differs from a rebuild"
            );
            Ok(Ok((index, refresh)))
        }
        (Err(warm), Err(cold)) => {
            assert_eq!(
                warm.to_string(),
                cold.to_string(),
                "the refresh failed differently from a fresh read"
            );
            Ok(Err(warm.to_string()))
        }
        (Ok((_, refresh)), Err(cold)) => {
            Err(format!("{refresh:?} served an index a fresh read refuses: {cold}").into())
        }
        (Err(warm), Ok(_)) => {
            Err(format!("the refresh failed where a fresh read did not: {warm}").into())
        }
    }
}

/// Refresh the vault's index, which must succeed, and check it against a
/// full build of a fresh catalog read at the same revision.
fn refresh(
    vault: &mneme_desktop::notes::Vault,
) -> Fallible<(mneme_notes::vault::NoteIndex, IndexRefresh)> {
    compare(vault)?.map_err(Into::into)
}

fn save(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    source: &str,
) -> Outcome {
    let mut controller = vault.open_note(document)?;
    controller.set_draft(source)?;
    controller.save_draft()?;
    Ok(())
}

fn updated(reread: Vec<mneme_core::RecordId>) -> IndexRefresh {
    IndexRefresh::Updated {
        reread,
        dropped: Vec::new(),
    }
}

fn random_identity() -> Fallible<[u8; 16]> {
    Ok(mneme_store::payload::random_bytes()?)
}

/// Commit `records` in `scope` straight through the store, as a peer or an
/// importer would, without a working file.
fn commit(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    records: Vec<mneme_store::RecordDraft>,
) -> Outcome {
    commit_with_blobs(root, scope, records, Vec::new())
}

/// [`commit`], with the source bytes the records name.
fn commit_with_blobs(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
) -> Outcome {
    let mut workspace = mneme_store::Workspace::open(root, config())?;
    let base = workspace.current_revision()?;
    workspace.commit(mneme_store::CommitCommand {
        base,
        actor: "ui-test".to_owned(),
        scope: scope.clone(),
        idempotency_key: hex(&random_identity()?),
        records,
        source_blobs,
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;
    Ok(())
}

fn hex(bytes: &[u8; 16]) -> String {
    mneme_core::RecordId::from_bytes(*bytes).to_hex()
}

/// A new document reading `from`'s source record at its current revision,
/// as a version-one document's local source reference does.
fn share_source(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    from: mneme_core::RecordId,
    number: u64,
) -> Fallible<mneme_core::RecordId> {
    document_reading(
        root,
        scope,
        from,
        &format!("Shared {number}"),
        &format!("shared-{number}.adoc"),
    )
}

/// A new document titled `title` at `path` reading the current source of
/// note `from`, committed straight through the store.
fn document_reading(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    from: mneme_core::RecordId,
    title: &str,
    path: &str,
) -> Fallible<mneme_core::RecordId> {
    let workspace = mneme_store::Workspace::open(root, config())?;
    let current = workspace
        .current_record(from)?
        .ok_or("the shared note is missing")?;
    drop(workspace);
    let view = mneme_doc::DocumentView::parse(current.clone())?;
    document_of_source(root, scope, &current, view.source.source, title, path)
}

/// A new document titled `title` at `path` whose source is the current
/// revision of `source`, shaped like `template`.
fn document_of_source(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    template: &mneme_core::RecordEnvelope,
    source: mneme_core::RecordId,
    title: &str,
    path: &str,
) -> Fallible<mneme_core::RecordId> {
    let mut payload = template.payload.clone();
    payload.insert("title", mneme_core::Value::string(title.to_owned()));
    payload.insert("path", mneme_core::Value::string(path.to_owned()));
    payload.insert(
        "source-revision",
        mneme_core::Reference::Local {
            target: source,
            kind: mneme_core::RecordKind::SourceRevision,
        }
        .to_value(),
    );
    let document = mneme_core::RecordId::from_bytes(random_identity()?);
    commit(
        root,
        scope,
        vec![mneme_store::RecordDraft {
            schema_version: template.schema_version,
            kind: mneme_core::RecordKind::Document,
            record_id: document,
            revision_id: mneme_core::RevisionId::from_bytes(random_identity()?),
            predecessor: None,
            scope: scope.clone(),
            payload,
        }],
    )?;
    Ok(document)
}

/// Commit a new revision of `document` in `to`, as promoting a hypothesis
/// record into an operational scope does.
fn promote(
    root: &std::path::Path,
    document: mneme_core::RecordId,
    to: &mneme_core::ScopeId,
) -> Outcome {
    let workspace = mneme_store::Workspace::open(root, config())?;
    let current = workspace
        .current_record(document)?
        .ok_or("the promoted note is missing")?;
    drop(workspace);
    commit(
        root,
        to,
        vec![mneme_store::RecordDraft {
            schema_version: current.schema_version,
            kind: current.kind,
            record_id: document,
            revision_id: mneme_core::RevisionId::from_bytes(random_identity()?),
            predecessor: Some(current.revision_id),
            scope: to.clone(),
            payload: current.payload,
        }],
    )
}

/// A quarter second of 8 kHz mono 16-bit silence with one click, as WAV.
fn wav() -> Fallible<Vec<u8>> {
    let samples: Vec<i16> = (0..2_000_i16)
        .map(|sample| if sample == 1_000 { 4_000 } else { 0 })
        .collect();
    let data_bytes = u32::try_from(samples.len() * 2)?;
    let mut bytes = Vec::with_capacity(44 + samples.len() * 2);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&8_000_u32.to_le_bytes());
    bytes.extend_from_slice(&16_000_u32.to_le_bytes());
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_bytes.to_le_bytes());
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    Ok(bytes)
}

fn import_audio(
    vault: &mneme_desktop::notes::Vault,
    title: &str,
) -> Fallible<mneme_desktop::model::media::intake::ImportedAudio> {
    Ok(vault.import_audio(
        &wav()?,
        title,
        &mneme_desktop::model::media::intake::AudioOrigin::File {
            name: format!("{title}.wav"),
        },
    )?)
}

/// The embed a note writes to show `capture`.
fn embed(capture: mneme_core::SourcePin) -> String {
    let target =
        mneme_notes::linking::media::target(mneme_notes::linking::media::Medium::Audio, capture);
    format!("![clip]({target})\n")
}

/// One recognized text a run read from a capture, and its one segment.
#[derive(Clone, Copy, Debug)]
struct Recognized {
    capture: mneme_core::SourcePin,
    digest: mneme_core::ContentDigest,
    /// The capture's audio clock and length in ticks.
    clock: (mneme_core::TimeBase, u64),
    text: mneme_core::SourcePin,
    run: mneme_core::RecordId,
    segment: mneme_core::RecordId,
    segment_revision: mneme_core::RevisionId,
    span: mneme_core::SourceSpan,
}

/// Commit memory records and source bytes in `scope` through the engine.
fn commit_memory(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
) -> Outcome {
    let mut workspace = mneme_store::Workspace::open(root, config())?;
    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).commit(
        mneme_memory::Batch {
            actor: "ui-test".to_owned(),
            scope: scope.clone(),
            idempotency_key: hex(&random_identity()?),
            records,
            source_blobs,
            publications: Vec::new(),
        },
    )?;
    Ok(())
}

/// An eighth of the capture's audio starting `start` thousandths of the way
/// through it, on its own clock.
fn audio_at(
    (time_base, duration): (mneme_core::TimeBase, u64),
    start: u64,
) -> mneme_core::MediaLocation {
    let start_tick = duration.saturating_mul(start.min(800)) / 1_000;
    mneme_core::MediaLocation::Audio {
        start_tick,
        end_tick: start_tick.saturating_add(duration / 8).min(duration),
        time_base,
        channel: 0,
    }
}

/// A complete machine recognition of `capture` reading `words`, aligned by
/// one segment `start` thousandths of the way through it, committed as a
/// competing output of the capture.
fn recognize(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    capture: mneme_core::SourcePin,
    words: &str,
    start: u64,
) -> Fallible<Recognized> {
    recognize_from(root, scope, capture, capture, words, start)
}

/// [`recognize`], with the recognized text derived from `from` rather than
/// from the capture. The engine binds recognized text only to a run reading
/// the text's own input, so such a text is committed straight through the
/// store, as a peer whose lineage arrives later would leave it.
fn recognize_from(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    capture: mneme_core::SourcePin,
    from: mneme_core::SourcePin,
    words: &str,
    start: u64,
) -> Fallible<Recognized> {
    let (digest, clock) = audio_of(root, capture)?;
    let text = mneme_core::SourcePin::new(
        mneme_core::RecordId::from_bytes(random_identity()?),
        mneme_core::RevisionId::from_bytes(random_identity()?),
    );
    let last = u64::try_from(words.len())?.saturating_sub(1);
    let recognized = Recognized {
        capture,
        digest,
        clock,
        text,
        run: mneme_core::RecordId::from_bytes(random_identity()?),
        segment: mneme_core::RecordId::from_bytes(random_identity()?),
        segment_revision: mneme_core::RevisionId::from_bytes(random_identity()?),
        span: mneme_core::SourceSpan::new(0, last)?,
    };
    let (text_record, text_blob) = mneme_memory::build_recognized_source(
        text.source(),
        text.revision(),
        scope,
        mneme_memory::SourceOptions {
            bytes: words.as_bytes(),
            media_type: "text/plain; charset=utf-8",
            entity: None,
            path_hint: None,
        },
        from,
    )?;
    let records = vec![
        text_record,
        run_record(scope, &recognized, words)?,
        segment_record(scope, &recognized, recognized.segment_revision, start)?,
    ];
    if from == capture {
        commit_memory(root, scope, records, vec![text_blob])?;
    } else {
        commit_with_blobs(root, scope, records, vec![text_blob])?;
    }
    Ok(recognized)
}

/// The digest of capture `capture`'s audio, with its clock and length.
fn audio_of(
    root: &std::path::Path,
    capture: mneme_core::SourcePin,
) -> Fallible<(mneme_core::ContentDigest, (mneme_core::TimeBase, u64))> {
    let workspace = mneme_store::Workspace::open(root, config())?;
    let original = workspace
        .current_record(capture.source())?
        .ok_or("the capture is missing")?;
    drop(workspace);
    let original = mneme_memory::SourceView::parse(original)?;
    let Some(mneme_core::MediaExtent::Audio {
        duration_ticks,
        time_base,
        ..
    }) = original.media_extent
    else {
        return Err("the capture is not audio".into());
    };
    match original.content {
        mneme_core::SourceContent::Retained(retained) => {
            Ok((retained.digest(), (time_base, duration_ticks)))
        }
        mneme_core::SourceContent::Unavailable { reason } => Err(reason.into()),
    }
}

/// The run of `recognized`, which output `words`.
fn run_record(
    scope: &mneme_core::ScopeId,
    recognized: &Recognized,
    words: &str,
) -> Fallible<mneme_store::RecordDraft> {
    Ok(mneme_memory::build_recognition_run(
        recognized.run,
        mneme_core::RevisionId::from_bytes(random_identity()?),
        scope,
        mneme_memory::RecognitionRunOptions {
            page: None,
            input: recognized.capture,
            input_digest: recognized.digest,
            output: recognized.text,
            output_digest: mneme_core::ContentDigest::of_source_bytes(words.as_bytes()),
            model: "fixture-recognizer@sha256:01",
            runtime: "fixture-runtime",
            adapter: "fixture-adapter",
            preprocessing: "none",
            configuration: "fixture",
            segments: &[recognized.segment],
            coverage: mneme_core::RecognitionCoverage::new(1, 1)?,
            status: mneme_core::RecognitionStatus::Complete,
            scores: &[],
            alternatives: &[],
            covers: mneme_core::CapturePart::Whole,
        },
    )?)
}

/// Revision `revision` of the segment of `recognized`, located `start`
/// thousandths of the way through its capture.
fn segment_record(
    scope: &mneme_core::ScopeId,
    recognized: &Recognized,
    revision: mneme_core::RevisionId,
    start: u64,
) -> Fallible<mneme_store::RecordDraft> {
    let location = audio_at(recognized.clock, start);
    Ok(mneme_memory::build_recognition_segment(
        recognized.segment,
        revision,
        scope,
        mneme_memory::RecognitionSegmentOptions {
            run: Some(recognized.run),
            text_source: recognized.text,
            span: recognized.span,
            media_source: recognized.capture,
            media_digest: recognized.digest,
            location: &location,
            block: None,
        },
    )?)
}

/// Move the segment of `recognized` to `start`, as a new revision of the
/// segment record.
fn move_segment(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    recognized: &mut Recognized,
    start: u64,
) -> Outcome {
    let revision = mneme_core::RevisionId::from_bytes(random_identity()?);
    let mut moved = segment_record(scope, recognized, revision, start)?;
    moved.predecessor = Some(recognized.segment_revision);
    commit_memory(root, scope, vec![moved], Vec::new())?;
    recognized.segment_revision = revision;
    Ok(())
}

/// The texts `capture` presents in `scope`, and its alternatives.
fn selection(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    capture: mneme_core::SourcePin,
) -> Fallible<(Vec<mneme_core::SourcePin>, Vec<mneme_core::SourcePin>)> {
    let mut workspace = mneme_store::Workspace::open(root, config())?;
    let selection = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .view()?
        .capture_texts(capture, scope);
    Ok((
        selection.selected.iter().map(|text| text.pin).collect(),
        selection.alternatives.iter().map(|text| text.pin).collect(),
    ))
}

/// The notes a refresh read again.
fn reread_by(refresh: &IndexRefresh) -> Fallible<Vec<mneme_core::RecordId>> {
    match refresh {
        IndexRefresh::Updated { reread, .. } => Ok(reread.clone()),
        IndexRefresh::Cached | IndexRefresh::Rebuilt(_) => {
            Err(format!("the commit was not applied as a delta: {refresh:?}").into())
        }
    }
}

#[test]
fn recognition_changes_reread_the_notes_embedding_the_capture_and_no_others() -> Outcome {
    let temp = workspace()?;
    let cedar = scope()?;
    let root = temp.path();
    let vault = vault(root, cedar.clone());
    let clip = import_audio(&vault, "Clip")?;
    let reader = vault.create_note("Reader", mneme_notes::Format::AsciiDoc)?;
    save(
        &vault,
        reader,
        &format!("= Reader\n\n{}", embed(clip.capture)),
    )?;
    let other = import_audio(&vault, "Other clip")?;
    let bystander = vault.create_note("Bystander", mneme_notes::Format::AsciiDoc)?;
    save(
        &vault,
        bystander,
        &format!("= Bystander\n\n{}", embed(other.capture)),
    )?;
    refresh(&vault)?;
    let embedding_clip = |reread: &[mneme_core::RecordId]| {
        reread.contains(&reader) && reread.contains(&clip.document)
    };

    // A first recognition, then a competing one that is preferred over it.
    let first = recognize(root, &cedar, clip.capture, "first words", 0)?;
    let reread = reread_by(&refresh(&vault)?.1)?;
    assert!(embedding_clip(&reread), "{reread:?}");
    assert!(!reread.contains(&bystander), "{reread:?}");
    let mut second = recognize(root, &cedar, clip.capture, "second words", 300)?;
    let reread = reread_by(&refresh(&vault)?.1)?;
    assert!(embedding_clip(&reread), "{reread:?}");
    assert!(!reread.contains(&bystander), "{reread:?}");
    let (selected, alternatives) = selection(root, &cedar, clip.capture)?;
    assert_eq!(selected, vec![second.text]);
    assert_eq!(alternatives, vec![first.text]);

    // An ordinary note reads the unselected text as its own source.
    let template = mneme_store::Workspace::open(root, config())?
        .current_record(reader)?
        .ok_or("the reader is missing")?;
    let quoting = document_of_source(
        root,
        &cedar,
        &template,
        first.text.source(),
        "Quoting",
        "quoting.adoc",
    )?;
    assert_eq!(refresh(&vault)?.1, updated(vec![quoting]));

    // Moving the selected text's segment changes where it lies on the clip.
    move_segment(root, &cedar, &mut second, 600)?;
    let reread = reread_by(&refresh(&vault)?.1)?;
    assert!(embedding_clip(&reread), "{reread:?}");
    assert!(!reread.contains(&bystander), "{reread:?}");

    // Choosing the alternative corrects it, making it the preferred text:
    // every note embedding the clip is read again, not only the note
    // reading the text, and nothing embedding another capture.
    vault.choose_recognized_text(clip.capture, first.text, &selected)?;
    let reread = reread_by(&refresh(&vault)?.1)?;
    assert!(embedding_clip(&reread), "{reread:?}");
    assert!(reread.contains(&quoting), "{reread:?}");
    assert!(!reread.contains(&bystander), "{reread:?}");
    let (selected, _) = selection(root, &cedar, clip.capture)?;
    assert_eq!(
        selected
            .iter()
            .map(|text| text.source())
            .collect::<Vec<_>>(),
        vec![first.text.source()]
    );

    // A recognition of the other capture reads only its embedding notes.
    recognize(root, &cedar, other.capture, "unrelated words", 0)?;
    let reread = reread_by(&refresh(&vault)?.1)?;
    assert!(reread.contains(&bystander), "{reread:?}");
    assert!(!reread.contains(&reader), "{reread:?}");
    Ok(())
}

#[test]
fn a_change_to_an_ancestor_of_recognized_text_rereads_its_embedding_notes() -> Outcome {
    let temp = workspace()?;
    let cedar = scope()?;
    let root = temp.path();
    let vault = vault(root, cedar.clone());
    let clip = import_audio(&vault, "Clip")?;
    let reader = vault.create_note("Reader", mneme_notes::Format::AsciiDoc)?;
    save(
        &vault,
        reader,
        &format!("= Reader\n\n{}", embed(clip.capture)),
    )?;
    // The recognized text derives from a source no run, segment or note
    // names: only the text's lineage reaches it.
    let first = mneme_core::RevisionId::from_bytes(random_identity()?);
    let (first_record, first_blob) = mneme_memory::build_source(
        mneme_core::RecordId::from_bytes(random_identity()?),
        first,
        &cedar,
        plain_text(b"first words"),
    )?;
    let ancestor = mneme_core::SourcePin::new(first_record.record_id, first);
    commit_memory(root, &cedar, vec![first_record], vec![first_blob])?;
    recognize_from(root, &cedar, clip.capture, ancestor, "late words", 0)?;
    refresh(&vault)?;
    // A later revision of the ancestor may change whether the text's
    // lineage resolves in the view recognized text is read through, so the
    // note embedding the clip is read again and matches a full read.
    let (mut later, later_blob) = mneme_memory::build_source(
        ancestor.source(),
        mneme_core::RevisionId::from_bytes(random_identity()?),
        &cedar,
        plain_text(b"earlier words"),
    )?;
    later.predecessor = Some(first);
    commit_memory(root, &cedar, vec![later], vec![later_blob])?;
    let reread = reread_by(&refresh(&vault)?.1)?;
    assert!(reread.contains(&reader), "{reread:?}");
    Ok(())
}

/// A new source in `scope` reading `bytes`, committed through the engine.
fn commit_plain_source(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    bytes: &'static [u8],
) -> Fallible<mneme_core::SourcePin> {
    let revision = mneme_core::RevisionId::from_bytes(random_identity()?);
    let (record, blob) = mneme_memory::build_source(
        mneme_core::RecordId::from_bytes(random_identity()?),
        revision,
        scope,
        plain_text(bytes),
    )?;
    let pin = mneme_core::SourcePin::new(record.record_id, revision);
    commit_memory(root, scope, vec![record], vec![blob])?;
    Ok(pin)
}

fn plain_text(bytes: &'static [u8]) -> mneme_memory::SourceOptions<'static> {
    mneme_memory::SourceOptions {
        bytes,
        media_type: "text/plain; charset=utf-8",
        entity: None,
        path_hint: None,
    }
}

#[test]
fn a_change_to_an_ancestor_of_the_selected_text_revision_rereads_its_embedding_notes() -> Outcome {
    let temp = workspace()?;
    let cedar = scope()?;
    let root = temp.path();
    let vault = vault(root, cedar.clone());
    let clip = import_audio(&vault, "Clip")?;
    let reader = vault.create_note("Reader", mneme_notes::Format::AsciiDoc)?;
    save(
        &vault,
        reader,
        &format!("= Reader\n\n{}", embed(clip.capture)),
    )?;
    let recognized = recognize(root, &cedar, clip.capture, "first words", 0)?;
    let ancestor = commit_plain_source(root, &cedar, b"other words")?;
    refresh(&vault)?;
    // A later revision of the run's text derives from a source the run's
    // own output revision never reaches. The engine selects that later
    // revision, and reads its status through its lineage.
    let current = mneme_core::RevisionId::from_bytes(random_identity()?);
    let (mut text, text_blob) = mneme_memory::build_recognized_source(
        recognized.text.source(),
        current,
        &cedar,
        plain_text(b"later words"),
        ancestor,
    )?;
    text.predecessor = Some(recognized.text.revision());
    commit_with_blobs(root, &cedar, vec![text], vec![text_blob])?;
    refresh(&vault)?;
    let (selected, _) = selection(root, &cedar, clip.capture)?;
    assert_eq!(
        selected,
        vec![mneme_core::SourcePin::new(
            recognized.text.source(),
            current
        )],
        "the run's output revision is not the selected one"
    );
    // Only the selected revision's lineage reaches the ancestor: a change
    // to it must still read the note embedding the clip again.
    let (mut later, later_blob) = mneme_memory::build_source(
        ancestor.source(),
        mneme_core::RevisionId::from_bytes(random_identity()?),
        &cedar,
        plain_text(b"changed words"),
    )?;
    later.predecessor = Some(ancestor.revision());
    commit_memory(root, &cedar, vec![later], vec![later_blob])?;
    let reread = reread_by(&refresh(&vault)?.1)?;
    assert!(reread.contains(&reader), "{reread:?}");
    Ok(())
}

/// The source revision note `document` reads now, and its current record.
fn source_of(
    root: &std::path::Path,
    document: mneme_core::RecordId,
) -> Fallible<(mneme_core::SourcePin, mneme_core::RecordEnvelope)> {
    let workspace = mneme_store::Workspace::open(root, config())?;
    let current = workspace
        .current_record(document)?
        .ok_or("the note is missing")?;
    let view = mneme_doc::DocumentView::parse(current.clone())?;
    let revision = if view.source_is_pinned {
        view.source.revision
    } else {
        workspace
            .current_record(view.source.source)?
            .ok_or("the note's source is missing")?
            .revision_id
    };
    Ok((
        mneme_core::SourcePin::new(view.source.source, revision),
        current,
    ))
}

/// A pinned reference to source revision `pin`.
fn pinned(pin: mneme_core::SourcePin) -> mneme_core::Value {
    mneme_core::Reference::Pinned {
        target: pin.source(),
        revision: pin.revision(),
        kind: mneme_core::RecordKind::SourceRevision,
    }
    .to_value()
}

/// Commit a new document shaped like `template` titled `title` at `path`,
/// with `fields` set in its payload.
fn commit_document(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    template: &mneme_core::RecordEnvelope,
    (title, path): (&str, &str),
    fields: Vec<(&str, mneme_core::Value)>,
) -> Fallible<mneme_core::RecordId> {
    let mut payload = template.payload.clone();
    payload.insert("title", mneme_core::Value::string(title.to_owned()));
    payload.insert("path", mneme_core::Value::string(path.to_owned()));
    for (field, value) in fields {
        payload.insert(field, value);
    }
    let document = mneme_core::RecordId::from_bytes(random_identity()?);
    commit(
        root,
        scope,
        vec![mneme_store::RecordDraft {
            schema_version: template.schema_version,
            kind: mneme_core::RecordKind::Document,
            record_id: document,
            revision_id: mneme_core::RevisionId::from_bytes(random_identity()?),
            predecessor: None,
            scope: scope.clone(),
            payload,
        }],
    )?;
    Ok(document)
}

#[test]
fn a_document_added_with_includes_is_decided_by_a_full_read() -> Outcome {
    let temp = workspace()?;
    let cedar = scope()?;
    let root = temp.path();
    let vault = vault(root, cedar.clone());
    let alpha = vault.create_note("Alpha", mneme_notes::Format::AsciiDoc)?;
    save(&vault, alpha, "= Alpha\n\nfirst words\n")?;
    let (earlier, _) = source_of(root, alpha)?;
    save(&vault, alpha, "= Alpha\n\nsecond words\n")?;
    let (_, template) = source_of(root, alpha)?;
    refresh(&vault)?;
    // The include names Alpha's earlier source revision: a full read walks
    // it and loads that source's retained history.
    commit_document(
        root,
        &cedar,
        &template,
        ("Including", "including.adoc"),
        vec![(
            "includes",
            mneme_core::Value::dictionary([(
                mneme_core::Value::string("alpha.adoc"),
                pinned(earlier),
            )]),
        )],
    )?;
    let (_, refreshed) = refresh(&vault)?;
    assert!(
        matches!(&refreshed, IndexRefresh::Rebuilt(reason) if reason.contains("includes")),
        "{refreshed:?}"
    );
    Ok(())
}

#[test]
fn a_pin_of_an_earlier_source_revision_is_counted_by_a_delta() -> Outcome {
    let temp = workspace()?;
    let cedar = scope()?;
    let root = temp.path();
    let vault = vault(root, cedar.clone());
    let alpha = vault.create_note("Alpha", mneme_notes::Format::AsciiDoc)?;
    save(&vault, alpha, "= Alpha\n\nfirst words\n")?;
    let (earlier, _) = source_of(root, alpha)?;
    save(&vault, alpha, "= Alpha\n\nsecond words\n")?;
    let (_, template) = source_of(root, alpha)?;
    refresh(&vault)?;
    // A document reading Alpha's earlier source revision makes a full read
    // load that source's history; the delta walks it by point reads.
    let keeping = commit_document(
        root,
        &cedar,
        &template,
        ("Keeping", "keeping.adoc"),
        vec![("source-revision", pinned(earlier))],
    )?;
    let (index, refreshed) = refresh(&vault)?;
    assert_eq!(refreshed, updated(vec![keeping]));
    assert_eq!(
        index.source(keeping),
        Some("= Alpha\n\nfirst words\n"),
        "the earlier revision is read through the loaded history"
    );
    // Each later revision of the source grows the history a full read loads.
    save(&vault, alpha, "= Alpha\n\nthird words\n")?;
    let (_, refreshed) = refresh(&vault)?;
    assert!(
        matches!(&refreshed, IndexRefresh::Updated { reread, .. } if reread.contains(&alpha)),
        "{refreshed:?}"
    );
    Ok(())
}

#[test]
fn a_delta_refuses_what_a_full_read_refuses_with_the_same_error() -> Outcome {
    let temp = workspace()?;
    let cedar = scope()?;
    let vault = vault(temp.path(), cedar.clone());
    let alpha = vault.create_note("Alpha", mneme_notes::Format::AsciiDoc)?;
    let (index, _) = refresh(&vault)?;
    let path = index
        .note(alpha)
        .map(|note| note.path.clone())
        .ok_or("alpha is not indexed")?;
    // A peer commits a second document at Alpha's logical path, in another
    // scope: a full read of the revision refuses it.
    document_reading(
        temp.path(),
        &mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch")?,
        alpha,
        "Impostor",
        &path,
    )?;
    let Err(error) = compare(&vault)? else {
        return Err("a warm index was served for a revision a full read refuses".into());
    };
    assert!(error.contains("share one logical path"), "{error}");
    let Err(cold) = self::vault(temp.path(), cedar).refresh_index() else {
        return Err("a fresh vault served the refused revision".into());
    };
    assert_eq!(cold.to_string(), error);
    assert!(mneme_desktop::notes::catalog::withholds_index(&cold));
    Ok(())
}

#[test]
fn note_commits_update_the_cached_index_from_the_revision_delta() -> Outcome {
    let temp = workspace()?;
    let vault = vault(temp.path(), scope()?);
    let (empty, first) = refresh(&vault)?;
    assert!(matches!(first, IndexRefresh::Rebuilt(_)), "{first:?}");
    let (again, reused) = refresh(&vault)?;
    assert_eq!(reused, IndexRefresh::Cached);
    assert_eq!(again, empty);

    let alpha = vault.create_note("Alpha", mneme_notes::Format::AsciiDoc)?;
    assert_eq!(refresh(&vault)?.1, updated(vec![alpha]));

    let beta = vault.create_note("Beta", mneme_notes::Format::Markdown)?;
    assert_eq!(refresh(&vault)?.1, updated(vec![beta]));
    save(&vault, beta, "# Beta\n\nSee [[Gamma]] #seeds.\n")?;
    let (index, edited) = refresh(&vault)?;
    assert_eq!(edited, updated(vec![beta]));
    let gamma_link = |index: &mneme_notes::vault::NoteIndex| {
        index.links(beta).and_then(|links| {
            links
                .outgoing
                .iter()
                .find(|link| link.target == "Gamma")
                .and_then(|link| link.resolved)
        })
    };
    assert_eq!(gamma_link(&index), None);
    assert_eq!(index.note_tags(beta), ["seeds"]);

    // Renaming Alpha resolves Beta's dangling link without reading Beta again.
    vault.rename_note(
        alpha,
        mneme_desktop::notes::creation::RenameRequest {
            title: "Gamma",
            path: "gamma.adoc",
        },
    )?;
    let (index, renamed) = refresh(&vault)?;
    assert_eq!(renamed, updated(vec![alpha]));
    assert_eq!(gamma_link(&index), Some(alpha));
    let backlinks = index.links(alpha).ok_or("alpha links")?.backlinks;
    assert_eq!(
        backlinks
            .iter()
            .map(|note| note.document)
            .collect::<Vec<_>>(),
        vec![beta]
    );

    vault.archive_note(alpha)?;
    let (index, archived) = refresh(&vault)?;
    assert_eq!(archived, updated(vec![alpha]));
    assert_eq!(
        index.note(alpha).map(|note| note.path.as_str()),
        Some("archive/gamma.adoc")
    );
    vault.restore_note(alpha)?;
    assert_eq!(refresh(&vault)?.1, updated(vec![alpha]));

    // A note of another scope changes the revision but no note of this one.
    self::vault(
        temp.path(),
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch")?,
    )
    .create_note("Birch note", mneme_notes::Format::AsciiDoc)?;
    let (index, elsewhere) = refresh(&vault)?;
    assert_eq!(elsewhere, updated(Vec::new()));
    assert_eq!(index.total(), 2);

    // A draft lives outside the ledger: the revision is unchanged, so the
    // cached index is reused with the draft flag read again.
    let mut controller = vault.open_note(alpha)?;
    controller.set_draft("= Gamma\n\nunsaved words\n")?;
    let (index, drafted) = refresh(&vault)?;
    assert_eq!(drafted, IndexRefresh::Cached);
    assert!(index.note(alpha).is_some_and(|note| note.pending_draft));
    Ok(())
}

#[test]
fn forgetting_a_note_reads_every_note_again_and_never_serves_it() -> Outcome {
    let temp = workspace()?;
    let vault = vault(temp.path(), scope()?);
    let alpha = vault.create_note("Alpha", mneme_notes::Format::AsciiDoc)?;
    save(&vault, alpha, "= Alpha\n\nA forgettable aubergine.\n")?;
    let beta = vault.create_note("Beta", mneme_notes::Format::AsciiDoc)?;
    save(&vault, beta, "= Beta\n\nSee [[Alpha]].\n")?;
    let (index, _) = refresh(&vault)?;
    assert_eq!(index.links(alpha).ok_or("links")?.backlinks.len(), 1);

    vault.delete_note(alpha)?;
    let (index, forgot) = refresh(&vault)?;
    assert!(matches!(forgot, IndexRefresh::Rebuilt(_)), "{forgot:?}");
    assert!(index.note(alpha).is_none());
    assert!(index.source(alpha).is_none());
    let search = mneme_notes::search::run(&index, "aubergine", 10)
        .map_err(|refusal| format!("{refusal:?}"))?;
    assert!(
        search.hits.is_empty(),
        "a forgotten source is never searched"
    );
    assert_eq!(
        index
            .links(beta)
            .ok_or("beta links")?
            .outgoing
            .iter()
            .map(|link| link.resolved)
            .collect::<Vec<_>>(),
        vec![None]
    );
    assert_eq!(refresh(&vault)?.1, IndexRefresh::Cached);
    Ok(())
}

#[test]
fn a_vault_without_a_cached_index_reads_every_note_and_clones_share_one() -> Outcome {
    let temp = workspace()?;
    let vault = vault(temp.path(), scope()?);
    vault.create_note("Alpha", mneme_notes::Format::AsciiDoc)?;
    refresh(&vault)?;
    let clone = vault.clone();
    assert_eq!(refresh(&clone)?.1, IndexRefresh::Cached);
    let fresh = self::vault(temp.path(), scope()?);
    assert_eq!(
        refresh(&fresh)?.1,
        IndexRefresh::Rebuilt("no index was cached".to_owned())
    );
    Ok(())
}

#[test]
fn a_pending_restore_refuses_even_a_cached_index() -> Outcome {
    let temp = workspace()?;
    let vault = vault(temp.path(), scope()?);
    let alpha = vault.create_note("Alpha", mneme_notes::Format::AsciiDoc)?;
    save(&vault, alpha, "= Alpha\n\nrestored plaintext\n")?;
    refresh(&vault)?;
    assert_eq!(refresh(&vault)?.1, IndexRefresh::Cached);
    // The workspace is replaced by a restore whose suppression ledger is
    // not applied yet: the engine refuses every read until it is.
    mneme_store::Workspace::open_restored(temp.path(), config())?;
    for reader in [vault.clone(), vault.clone()] {
        let Err(error) = reader.refresh_index() else {
            return Err("a restore-pending workspace served the cached index".into());
        };
        assert!(
            error.to_string().contains("suppression ledger"),
            "the engine's denial is returned as it is: {error}"
        );
        assert!(reader.index().is_err());
    }
    Ok(())
}

#[test]
fn a_changed_note_never_hides_another_note_reading_its_source() -> Outcome {
    let temp = workspace()?;
    let cedar = scope()?;
    let vault = vault(temp.path(), cedar.clone());
    let alpha = vault.create_note("Alpha", mneme_notes::Format::AsciiDoc)?;
    save(&vault, alpha, "= Alpha\n\nfirst words\n")?;
    refresh(&vault)?;
    let shared = share_source(temp.path(), &cedar, alpha, 1)?;
    let (index, added) = refresh(&vault)?;
    assert_eq!(added, updated(vec![shared]));
    assert_eq!(index.source(shared), index.source(alpha));
    // One commit changes Alpha and the source record both notes read.
    save(&vault, alpha, "= Alpha\n\nsecond words\n")?;
    let (index, edited) = refresh(&vault)?;
    let IndexRefresh::Updated { reread, .. } = edited else {
        return Err(format!("the edit was not applied as a delta: {edited:?}").into());
    };
    assert!(reread.contains(&alpha));
    assert!(
        reread.contains(&shared),
        "the other note reading the changed source was skipped"
    );
    assert_eq!(index.source(shared), Some("= Alpha\n\nsecond words\n"));
    Ok(())
}

#[test]
fn a_change_rereads_only_the_media_notes_that_read_it() -> Outcome {
    let temp = workspace()?;
    let vault = vault(temp.path(), scope()?);
    let clip = import_audio(&vault, "Clip")?;
    let reader = vault.create_note("Reader", mneme_notes::Format::AsciiDoc)?;
    save(
        &vault,
        reader,
        &format!("= Reader\n\n{}", embed(clip.capture)),
    )?;
    let (index, _) = refresh(&vault)?;
    assert_eq!(
        index.media_dependents(),
        [clip.document, reader].into_iter().collect()
    );
    // An unrelated note and a note of another scope commit sources and
    // documents; neither reads the capture, so no media note is read again.
    let plain = vault.create_note("Plain", mneme_notes::Format::AsciiDoc)?;
    assert_eq!(refresh(&vault)?.1, updated(vec![plain]));
    save(&vault, plain, "= Plain\n\nno media here\n")?;
    assert_eq!(refresh(&vault)?.1, updated(vec![plain]));
    self::vault(
        temp.path(),
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch")?,
    )
    .create_note("Birch note", mneme_notes::Format::AsciiDoc)?;
    assert_eq!(refresh(&vault)?.1, updated(Vec::new()));
    // A second original is a captured source no note reads yet.
    let other = import_audio(&vault, "Other clip")?;
    assert_eq!(refresh(&vault)?.1, updated(vec![other.document]));
    Ok(())
}

/// A small deterministic generator (SplitMix64), so every failure replays from
/// its seed.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next().checked_rem(bound.max(1)).unwrap_or(0)
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    fn choose<T: Copy>(&mut self, choices: &[T]) -> Option<T> {
        let position = self.below(choices.len() as u64) as usize;
        choices.get(position).copied()
    }
}

/// One operation of a random history.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Operation {
    Create,
    Edit,
    Rename,
    Archive,
    Forget,
    Share,
    Promote,
    Draft,
    Capture,
    /// A competing recognition of a capture.
    Recognize,
    /// Choosing an alternative recognized text over the selected one.
    Choose,
    /// Moving a recognized text's segment on its capture.
    MoveSegment,
}

/// What the comparisons after every commit of the histories found.
#[derive(Default)]
struct Tally {
    /// Commits made by each operation.
    applied: std::collections::BTreeMap<Operation, u32>,
    deltas: u32,
    unexpected: Vec<String>,
}

/// A seeded random history driven through a real workspace and vault.
struct History {
    random: Seeded,
    seed: u64,
    root: std::path::PathBuf,
    cedar: mneme_core::ScopeId,
    vault: mneme_desktop::notes::Vault,
    ideas: mneme_desktop::notes::Vault,
    /// Notes the vault created and still lists.
    notes: Vec<mneme_core::RecordId>,
    /// Captured clips still listed: the note each was imported as, and the
    /// capture.
    clips: Vec<(mneme_core::RecordId, mneme_core::SourcePin)>,
    /// Recognized texts of listed clips.
    recognized: Vec<Recognized>,
    created: u64,
    tally: Tally,
}

impl History {
    fn title(&mut self) -> String {
        let number = self.random.below(self.created.saturating_add(1));
        format!("Note {number}")
    }

    /// A source with links, tags, block ids and references, and embeds.
    fn source(&mut self, title: &str) -> String {
        let mut text = format!("= {title}\n\n");
        for _ in 0..self.random.below(5) {
            match self.random.below(6) {
                0 => text.push_str(&format!("See [[{}]].\n", self.title())),
                1 => text.push_str(&format!("Tagged #t{}.\n", self.random.below(3))),
                2 => text.push_str(&format!("A marked line ^blk{}\n", self.random.below(3))),
                3 => text.push_str(&format!("Quoted ((blk{}))\n", self.random.below(3))),
                4 => {
                    if let Some((_, capture)) = self.random.choose(&self.clips) {
                        text.push_str(&embed(capture));
                    }
                }
                _ => text.push_str("plain words\n"),
            }
        }
        text
    }

    /// Compare the vault's refreshed index, or its error, with a fresh read
    /// right after one commit of `operation`. Only a forget may read every
    /// note again, and no read may fail.
    fn check(&mut self, operation: Operation) -> Outcome {
        let count = self.tally.applied.entry(operation).or_default();
        *count = count.saturating_add(1);
        let at = format!("seed {} commit {count} of {operation:?}", self.seed);
        match compare(&self.vault)? {
            Ok((_, IndexRefresh::Updated { .. })) => {
                self.tally.deltas = self.tally.deltas.saturating_add(1);
            }
            Ok((_, IndexRefresh::Cached)) => {}
            Ok((_, IndexRefresh::Rebuilt(reason))) => {
                if operation != Operation::Forget {
                    self.tally.unexpected.push(format!("{at}: {reason}"));
                }
            }
            Err(error) => self.tally.unexpected.push(format!("{at} failed: {error}")),
        }
        Ok(())
    }

    /// A competing recognition of a random listed clip, or a new clip when
    /// there is none.
    fn recognize_one(&mut self) -> Outcome {
        let Some((_, capture)) = self.random.choose(&self.clips) else {
            return self.capture_one();
        };
        let words = format!("heard {} words", self.random.below(1_000));
        let start = self.random.below(800);
        let recognized = recognize(&self.root, &self.cedar, capture, &words, start)?;
        self.recognized.push(recognized);
        self.check(Operation::Recognize)
    }

    fn capture_one(&mut self) -> Outcome {
        self.created = self.created.saturating_add(1);
        let clip = import_audio(&self.vault, &format!("Clip {}", self.created))?;
        self.clips.push((clip.document, clip.capture));
        self.notes.push(clip.document);
        self.check(Operation::Capture)
    }

    /// Choose an alternative recognized text of a random clip that has one.
    fn choose_one(&mut self) -> Outcome {
        let mut choices = Vec::new();
        for (_, capture) in &self.clips {
            let (selected, alternatives) = selection(&self.root, &self.cedar, *capture)?;
            for alternative in alternatives {
                choices.push((*capture, alternative, selected.clone()));
            }
        }
        let position = usize::try_from(self.random.below(choices.len() as u64))?;
        let Some((capture, alternative, selected)) = choices.into_iter().nth(position) else {
            return self.recognize_one();
        };
        self.vault
            .choose_recognized_text(capture, alternative, &selected)?;
        self.check(Operation::Choose)
    }

    /// Move the segment of a random recognized text.
    fn move_one(&mut self) -> Outcome {
        let position = usize::try_from(self.random.below(self.recognized.len() as u64))?;
        let start = self.random.below(800);
        let Some(recognized) = self.recognized.get_mut(position) else {
            return self.recognize_one();
        };
        move_segment(&self.root, &self.cedar, recognized, start)?;
        self.check(Operation::MoveSegment)
    }

    /// Create a hypothesis note in the ideas scope, then promote it into the
    /// vault's scope.
    fn promote_one(&mut self) -> Outcome {
        self.created = self.created.saturating_add(1);
        let idea = self.ideas.create_note(
            &format!("Idea {}", self.created),
            mneme_notes::Format::AsciiDoc,
        )?;
        // The hypothesis commit changes no note of the vault's scope.
        self.check(Operation::Promote)?;
        promote(&self.root, idea, &self.cedar)?;
        self.check(Operation::Promote)
    }

    fn create_one(&mut self) -> Outcome {
        self.created = self.created.saturating_add(1);
        let title = format!("Note {}", self.created);
        let format = if self.random.chance(50) {
            mneme_notes::Format::Markdown
        } else {
            mneme_notes::Format::AsciiDoc
        };
        let note = self.vault.create_note(&title, format)?;
        self.notes.push(note);
        self.check(Operation::Create)
    }

    fn edit_one(&mut self, note: mneme_core::RecordId) -> Outcome {
        let title = self
            .vault
            .index()?
            .note(note)
            .map(|note| note.title.clone());
        let source = self.source(&title.unwrap_or_default());
        let mut controller = self.vault.open_note(note)?;
        controller.set_draft(&source)?;
        // A source equal to the committed one leaves nothing to save.
        if controller.state().draft.is_some() {
            controller.save_draft()?;
        }
        self.check(Operation::Edit)
    }

    fn rename_one(&mut self, note: mneme_core::RecordId) -> Outcome {
        self.created = self.created.saturating_add(1);
        let index = self.vault.index()?;
        let extension = index
            .note(note)
            .and_then(|summary| summary.path.rsplit_once('.').map(|(_, ext)| ext.to_owned()))
            .unwrap_or_else(|| "adoc".to_owned());
        let title = format!("Note {}", self.created);
        let path = format!("renamed-{}.{extension}", self.created);
        self.vault.rename_note(
            note,
            mneme_desktop::notes::creation::RenameRequest {
                title: &title,
                path: &path,
            },
        )?;
        self.check(Operation::Rename)
    }

    fn archive_one(&mut self, note: mneme_core::RecordId) -> Outcome {
        let is_archived = self.vault.index()?.note(note).is_some_and(|summary| {
            summary
                .path
                .starts_with(mneme_notes::linking::ARCHIVE_PREFIX)
        });
        if is_archived {
            self.vault.restore_note(note)?;
        } else {
            self.vault.archive_note(note)?;
        }
        self.check(Operation::Archive)
    }

    fn forget_one(&mut self, note: mneme_core::RecordId) -> Outcome {
        self.notes.retain(|known| *known != note);
        let forgotten: Vec<mneme_core::SourcePin> = self
            .clips
            .iter()
            .filter(|(document, _)| *document == note)
            .map(|(_, capture)| *capture)
            .collect();
        self.clips.retain(|(document, _)| *document != note);
        self.recognized
            .retain(|recognized| !forgotten.contains(&recognized.capture));
        self.vault.delete_note(note)?;
        self.check(Operation::Forget)
    }

    /// Apply one random operation, comparing after every commit it makes.
    /// Every failure propagates: none of these operations may be refused.
    fn operate(&mut self, operation: Operation) -> Outcome {
        match operation {
            Operation::Capture => return self.capture_one(),
            Operation::Recognize => return self.recognize_one(),
            Operation::Choose => return self.choose_one(),
            Operation::MoveSegment => return self.move_one(),
            Operation::Promote => return self.promote_one(),
            Operation::Create
            | Operation::Edit
            | Operation::Rename
            | Operation::Archive
            | Operation::Forget
            | Operation::Share
            | Operation::Draft => {}
        }
        let target = self.random.choose(&self.notes);
        match (operation, target) {
            (Operation::Create, _) | (_, None) => self.create_one(),
            (Operation::Edit, Some(note)) => self.edit_one(note),
            (Operation::Rename, Some(note)) => self.rename_one(note),
            (Operation::Archive, Some(note)) => self.archive_one(note),
            (Operation::Forget, Some(note)) => self.forget_one(note),
            (Operation::Share, Some(note)) => {
                self.created = self.created.saturating_add(1);
                share_source(&self.root, &self.cedar, note, self.created)?;
                self.check(Operation::Share)
            }
            (Operation::Draft, Some(note)) => {
                let mut controller = self.vault.open_note(note)?;
                controller.set_draft("= Drafted\n\nunsaved words\n")?;
                // No commit: the draft flag alone changes.
                self.check(Operation::Draft)
            }
            (
                Operation::Promote
                | Operation::Capture
                | Operation::Recognize
                | Operation::Choose
                | Operation::MoveSegment,
                Some(_),
            ) => Ok(()),
        }
    }
}

#[test]
fn random_histories_of_a_real_workspace_equal_a_full_rebuild_after_every_commit() -> Outcome {
    const OPERATIONS: [Operation; 16] = [
        Operation::Create,
        Operation::Edit,
        Operation::Edit,
        Operation::Edit,
        Operation::Rename,
        Operation::Archive,
        Operation::Forget,
        Operation::Share,
        Operation::Promote,
        Operation::Draft,
        Operation::Capture,
        Operation::Recognize,
        Operation::Recognize,
        Operation::Choose,
        Operation::MoveSegment,
        Operation::Edit,
    ];
    let mut tally = Tally::default();
    for seed in 0..4_u64 {
        let temp = workspace()?;
        let cedar = scope()?;
        let mut history = History {
            random: Seeded(seed),
            seed,
            root: temp.path().to_path_buf(),
            vault: vault(temp.path(), cedar.clone()),
            ideas: vault(
                temp.path(),
                mneme_core::ScopeId::new(mneme_core::ScopeClass::Hypothesis, "ideas")?,
            ),
            cedar,
            notes: Vec::new(),
            clips: Vec::new(),
            recognized: Vec::new(),
            created: 0,
            tally,
        };
        refresh(&history.vault)?;
        for _ in 0..40_u32 {
            let operation = history
                .random
                .choose(&OPERATIONS)
                .unwrap_or(Operation::Create);
            history.operate(operation)?;
        }
        tally = history.tally;
    }
    assert!(
        tally.unexpected.is_empty(),
        "a refresh failed, or a commit other than a forget read every note again: {:#?}",
        tally.unexpected
    );
    for operation in OPERATIONS {
        assert!(
            tally
                .applied
                .get(&operation)
                .is_some_and(|count| *count > 0),
            "{operation:?} never ran: {:?}",
            tally.applied
        );
    }
    assert!(tally.deltas > 60, "{} deltas applied", tally.deltas);
    Ok(())
}

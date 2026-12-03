//! Audio originals entering the vault: an imported file or a recording,
//! committed with its decoded extent and a note that embeds it, before any
//! transcription.

/// Where an audio original came from.
// Imported and recorded audio must retain distinct acquisition provenance.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioOrigin {
    /// A file the reader imported, by its name.
    File { name: String },
    /// A recording made in the app.
    Recording,
}

impl AudioOrigin {
    /// The imported file's name, when this original came from a file; other
    /// origins carry no path hint.
    fn path_hint(&self) -> Option<&str> {
        if let Self::File { name } = self {
            Some(name.as_str())
        } else {
            None
        }
    }
}

/// The most numbered variants of a title an import tries.
const MAX_TITLE_VARIANTS: u32 = 99;
/// How long the original, and then its note, keep trying to commit while
/// other commits, such as a running transcription's, move the workspace on:
/// a large original takes long enough to validate and store that a busy
/// transcription can overtake many attempts in a row.
const COMMIT_PATIENCE: std::time::Duration = std::time::Duration::from_secs(120);
/// The pause between such attempts.
const COMMIT_PAUSE: std::time::Duration = std::time::Duration::from_millis(50);

/// Whether a commit failed only because another commit came first, so
/// nothing was committed and a fresh attempt may succeed.
const fn is_stale_base(error: &crate::model::UiError) -> bool {
    matches!(
        error,
        crate::model::UiError::Document(mneme_doc::DocumentError::Store(
            mneme_store::Failure::StaleBase { .. }
        )) | crate::model::UiError::Engine(mneme_memory::EvidenceError::Store(
            mneme_store::Failure::StaleBase { .. }
        )) | crate::model::UiError::Store(mneme_store::Failure::StaleBase { .. })
    )
}

/// An admitted audio original and the note that embeds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedAudio {
    pub document: mneme_core::RecordId,
    /// The note's title: the one asked for, or its first free numbered
    /// variant.
    pub title: String,
    pub capture: mneme_core::SourcePin,
    pub probe: crate::model::audio::Probe,
}

/// An owned audio original's title and stable admission key, chosen by the
/// journal that owns the capture before its bytes finish arriving.
#[derive(Clone, Copy, Debug)]
pub struct OwnedAudio<'a> {
    /// The title the note is created with.
    pub title: &'a str,
    /// The capture's 32-hex-digit admission key.
    pub key: &'a str,
}

/// The retry wording for the note that embeds an already-saved original.
#[derive(Clone, Copy)]
struct AudioRetry(&'static str);

impl AudioRetry {
    /// The note follows an imported original.
    const IMPORTED: Self = Self(
        "the original was saved, but its note was not: the vault kept changing for two minutes, most likely by a running transcription",
    );
    /// The note follows an owned capture.
    const OWNED: Self = Self("the original was saved; retry creating its note");

    const fn message(self) -> &'static str {
        self.0
    }
}

/// The note source embedding `capture` under `title`.
fn audio_note_source(capture: mneme_core::SourcePin, title: &str) -> String {
    let target =
        mneme_notes::linking::media::target(mneme_notes::linking::media::Medium::Audio, capture);
    format!("# {title}\n\n![{title}]({target})\n")
}

/// The answer for one admitted audio original and its note.
fn imported_audio(
    document: mneme_core::RecordId,
    title: String,
    capture: mneme_core::SourcePin,
    probe: crate::model::audio::Probe,
) -> ImportedAudio {
    ImportedAudio {
        document,
        title,
        capture,
        probe,
    }
}

impl crate::notes::Vault {
    /// Commit an audio original and a note titled `title` that embeds it.
    ///
    /// The original must decode completely within the audio bounds; its
    /// extent is the decoded duration in milliseconds. An imported file is
    /// recorded as imported, a recording as captured.
    pub fn import_audio(
        &self,
        bytes: &[u8],
        title: &str,
        origin: &AudioOrigin,
    ) -> Result<ImportedAudio, crate::model::UiError> {
        let (title, probe, drafts) = self.admit_imported_audio(bytes, title, origin)?;
        let capture = patiently(
            || self.commit_audio(&drafts),
            "the vault kept changing for two minutes while the original was saved, most likely by a running transcription; nothing was saved, so try again when it finishes",
        )?;
        let document = self.create_audio_note(capture, &title, AudioRetry::IMPORTED)?;
        Ok(imported_audio(document, title, capture, probe))
    }

    /// Retry an owned capture with a stable admission identity. Crash recovery
    /// finds an already-created note even after it was renamed or archived.
    pub fn import_audio_owned(
        &self,
        bytes: &[u8],
        owned: OwnedAudio<'_>,
        origin: &AudioOrigin,
    ) -> Result<ImportedAudio, crate::model::UiError> {
        let (capture, probe, title) = self.admit_owned_audio(bytes, owned, origin)?;
        if let Some((document, title)) = self.note_for_capture(capture)? {
            return Ok(imported_audio(document, title, capture, probe));
        }
        let title = self.free_title(&title)?;
        let document = self.create_audio_note(capture, &title, AudioRetry::OWNED)?;
        Ok(imported_audio(document, title, capture, probe))
    }

    /// Admit an imported original under a free title, with its probe and drafts.
    fn admit_imported_audio(
        &self,
        bytes: &[u8],
        title: &str,
        origin: &AudioOrigin,
    ) -> Result<(String, crate::model::audio::Probe, AudioDrafts), crate::model::UiError> {
        let title = self.free_title(&crate::notes::validate_title(title)?)?;
        let probe = crate::model::audio::probe(bytes).map_err(crate::model::UiError::State)?;
        let drafts = self.audio_drafts(bytes, &title, origin, probe, None)?;
        Ok((title, probe, drafts))
    }

    /// Admit an owned original under its journal key, refusing a forgotten one.
    fn admit_owned_audio(
        &self,
        bytes: &[u8],
        owned: OwnedAudio<'_>,
        origin: &AudioOrigin,
    ) -> Result<(mneme_core::SourcePin, crate::model::audio::Probe, String), crate::model::UiError>
    {
        if owned.key.len() != 32 || !owned.key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(crate::model::UiError::State(
                "invalid owned capture key".to_owned(),
            ));
        }
        let probe = crate::model::audio::probe(bytes).map_err(crate::model::UiError::State)?;
        let title = crate::notes::validate_title(owned.title)?;
        let drafts = self.audio_drafts(bytes, &title, origin, probe, Some(owned.key))?;
        let capture = patiently(
            || self.commit_audio(&drafts),
            "the vault kept changing while the captured original was saved",
        )?;
        // Replay of a previously admitted but now forgotten original is denied.
        self.audio_bytes(capture)?;
        Ok((capture, probe, title))
    }

    /// Create the note that embeds a saved original.
    fn create_audio_note(
        &self,
        capture: mneme_core::SourcePin,
        title: &str,
        retry: AudioRetry,
    ) -> Result<mneme_core::RecordId, crate::model::UiError> {
        let source = audio_note_source(capture, title);
        patiently(
            || {
                self.create_note_from_source(crate::notes::creation::AuthoredNote {
                    title,
                    format: mneme_notes::Format::Markdown,
                    source: &source,
                })
            },
            retry.message(),
        )
    }

    /// An existing in-scope note that names exactly this original. Used only
    /// by recoverable intake, never as an authorization check for its bytes.
    pub fn note_for_capture(
        &self,
        capture: mneme_core::SourcePin,
    ) -> Result<Option<(mneme_core::RecordId, String)>, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let reads = mneme_doc::Documents::new(&mut workspace).current_reads()?;
        for note in reads.list_sources_in(self.scope()) {
            let bytes = reads.source_bytes(note.document_id)?;
            if let Ok(source) = std::str::from_utf8(&bytes)
                && mneme_notes::linking::media::references(source)
                    .iter()
                    .any(|r| r.source == capture.source() && r.revision == capture.revision())
            {
                let title = self.open_note(note.document_id)?.state().title.clone();
                return Ok(Some((note.document_id, title)));
            }
        }
        Ok(None)
    }

    /// `title`, or the first of `title 2`, `title 3`, … whose note path is
    /// free. Recordings are titled to the minute, and two made in one minute
    /// are two notes; the title is chosen before anything is committed.
    pub(super) fn free_title(&self, title: &str) -> Result<String, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let working = mneme_store::payload::working_directory(self.root())?;
        for variant in 1..=MAX_TITLE_VARIANTS {
            let candidate = if variant == 1 {
                title.to_owned()
            } else {
                crate::notes::validate_title(&format!("{title} {variant}"))?
            };
            let path = format!(
                "{}.{}",
                mneme_notes::linking::slug(&candidate),
                mneme_notes::Format::Markdown.extension()
            );
            let is_committed = mneme_doc::Documents::new(&mut workspace)
                .document_by_path(&path)?
                .is_some();
            if !is_committed && !working.join(&path).exists() {
                return Ok(candidate);
            }
        }
        Err(crate::model::UiError::Conflict(format!(
            "notes titled {title} through {title} {MAX_TITLE_VARIANTS} already exist"
        )))
    }

    /// The original's source record and bytes, built once for every attempt
    /// to commit them, with an identity of its own for each import.
    fn audio_drafts(
        &self,
        bytes: &[u8],
        title: &str,
        origin: &AudioOrigin,
        probe: crate::model::audio::Probe,
        owned_key: Option<&str>,
    ) -> Result<AudioDrafts, crate::model::UiError> {
        let (seed, record, revision) = audio_capture_identity(owned_key, bytes, title)?;
        let extent = audio_extent(probe)?;
        let options = audio_source_options(bytes, origin, probe);
        let source = AudioSource {
            record,
            revision,
            scope: self.scope(),
            options,
        };
        let (draft, blob) = audio_source_pair(origin, source, extent)?;
        Ok(AudioDrafts {
            pin: mneme_core::SourcePin::new(draft.record_id, draft.revision_id),
            seed,
            draft,
            blob,
        })
    }

    /// Commit the original at the workspace's current revision. A commit that
    /// lands first leaves the base stale and nothing committed; the caller
    /// tries again from the new revision.
    fn commit_audio(
        &self,
        drafts: &AudioDrafts,
    ) -> Result<mneme_core::SourcePin, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).commit(
            mneme_memory::Batch {
                actor: self.actor().to_owned(),
                scope: self.scope().clone(),
                idempotency_key: drafts.seed.clone(),
                records: vec![drafts.draft.clone()],
                source_blobs: vec![drafts.blob.clone()],
                publications: Vec::new(),
            },
        )?;
        Ok(drafts.pin)
    }
}

/// An audio original ready to commit: its pin, its idempotency key, and its
/// record and bytes.
struct AudioDrafts {
    pin: mneme_core::SourcePin,
    seed: String,
    draft: mneme_store::RecordDraft,
    blob: mneme_store::SourceBlobDraft,
}

/// The stable import identity and derived record/revision ids for one original.
fn audio_capture_identity(
    owned_key: Option<&str>,
    bytes: &[u8],
    title: &str,
) -> Result<(String, mneme_core::RecordId, mneme_core::RevisionId), crate::model::UiError> {
    let identity = match owned_key {
        Some(key) => key.to_owned(),
        None => mneme_store::payload::random_hex(16)?,
    };
    let seed = format!(
        "audio-capture:{}:{}:{title}",
        identity,
        mneme_core::ContentDigest::of_source_bytes(bytes).to_hex()
    );
    let record = super::super::derived_record_id(&seed)?;
    let revision = super::super::derived_revision_id(&seed)?;
    Ok((seed, record, revision))
}

fn audio_extent(
    probe: crate::model::audio::Probe,
) -> Result<mneme_core::MediaExtent, crate::model::UiError> {
    Ok(mneme_core::MediaExtent::Audio {
        duration_ticks: probe.duration_ms,
        time_base: mneme_core::TimeBase::new(1, 1000)
            .map_err(|message| crate::model::UiError::State(message.to_owned()))?,
        channels: u32::from(probe.channels),
    })
}

fn audio_source_options<'a>(
    bytes: &'a [u8],
    origin: &'a AudioOrigin,
    probe: crate::model::audio::Probe,
) -> mneme_memory::SourceOptions<'a> {
    mneme_memory::SourceOptions {
        bytes,
        media_type: probe.media_type,
        entity: None,
        path_hint: origin.path_hint(),
    }
}

fn audio_provenance(extent: mneme_core::MediaExtent) -> mneme_memory::SourceProvenance<'static> {
    mneme_memory::SourceProvenance {
        derivation: None,
        acquisition: mneme_core::Acquisition::Imported,
        derived_from: None,
        media_extent: Some(extent),
        media_transform: None,
        media_frame: None,
        ink_inventory: None,
        correction: None,
    }
}

struct AudioSource<'a> {
    record: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
    scope: &'a mneme_core::ScopeId,
    options: mneme_memory::SourceOptions<'a>,
}

fn audio_source_pair(
    origin: &AudioOrigin,
    source: AudioSource<'_>,
    extent: mneme_core::MediaExtent,
) -> mneme_memory::Result<(mneme_store::RecordDraft, mneme_store::SourceBlobDraft)> {
    match origin {
        AudioOrigin::File { .. } => mneme_memory::build_source_with_provenance(
            source.record,
            source.revision,
            source.scope,
            source.options,
            audio_provenance(extent),
        ),
        AudioOrigin::Recording => captured_audio_source(source, extent),
    }
}

fn captured_audio_source(
    source: AudioSource<'_>,
    extent: mneme_core::MediaExtent,
) -> mneme_memory::Result<(mneme_store::RecordDraft, mneme_store::SourceBlobDraft)> {
    mneme_memory::build_captured_source(
        source.record,
        source.revision,
        source.scope,
        source.options,
        extent,
    )
}

/// Run `commit` until it is not refused for a stale base, for at most
/// [`COMMIT_PATIENCE`], then refuse with `refusal`; nothing was committed
/// by a refused attempt.
#[allow(unknown_lints, ambient_clock)] // waiting out other commits is measured in time
pub(super) fn patiently<T>(
    mut commit: impl FnMut() -> Result<T, crate::model::UiError>,
    refusal: &str,
) -> Result<T, crate::model::UiError> {
    let started = std::time::Instant::now();
    loop {
        match commit() {
            Err(error) if is_stale_base(&error) => {
                if started.elapsed() >= COMMIT_PATIENCE {
                    return Err(crate::model::UiError::Conflict(refusal.to_owned()));
                }
                std::thread::sleep(COMMIT_PAUSE);
            }
            settled => return settled,
        }
    }
}

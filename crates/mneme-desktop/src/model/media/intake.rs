//! Audio originals entering the vault: an imported file or a recording,
//! committed with its decoded extent and a note that embeds it, before any
//! transcription.

/// Where an audio original came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioOrigin {
    /// A file the reader imported, by its name.
    File { name: String },
    /// A recording made in the app.
    Recording,
}

/// The most numbered variants of a title an import tries.
const MAX_TITLE_VARIANTS: u32 = 99;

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
        let title = self.free_title(&crate::notes::validate_title(title)?)?;
        let probe = crate::model::audio::probe(bytes).map_err(crate::model::UiError::State)?;
        let capture = self.commit_audio(bytes, &title, origin, probe)?;
        let target = mneme_notes::linking::media::target(
            mneme_notes::linking::media::Medium::Audio,
            capture,
        );
        let document = self.create_note_from_source(
            &title,
            mneme_notes::Format::Markdown,
            &format!("# {title}\n\n![{title}]({target})\n"),
        )?;
        Ok(ImportedAudio {
            document,
            capture,
            title,
            probe,
        })
    }

    /// `title`, or the first of `title 2`, `title 3`, … whose note path is
    /// free. Recordings are titled to the minute, and two made in one minute
    /// are two notes; the title is chosen before anything is committed.
    fn free_title(&self, title: &str) -> Result<String, crate::model::UiError> {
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

    /// Commit the original as one source at the workspace's current
    /// revision.
    fn commit_audio(
        &self,
        bytes: &[u8],
        title: &str,
        origin: &AudioOrigin,
        probe: crate::model::audio::Probe,
    ) -> Result<mneme_core::SourcePin, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let base = workspace.current_revision()?;
        let seed = format!(
            "audio-capture:{}:{}:{title}",
            base.to_hex(),
            mneme_core::ContentDigest::of_source_bytes(bytes).to_hex()
        );
        let record = super::super::derived_record_id(&seed)?;
        let revision = super::super::derived_revision_id(&seed)?;
        let extent = mneme_core::MediaExtent::Audio {
            duration_ticks: probe.duration_ms,
            time_base: mneme_core::TimeBase::new(1, 1000)
                .map_err(|message| crate::model::UiError::State(message.to_owned()))?,
            channels: u32::from(probe.channels),
        };
        let options = mneme_memory::SourceOptions {
            bytes,
            media_type: probe.media_type,
            entity: None,
            path_hint: match origin {
                AudioOrigin::File { name } => Some(name.as_str()),
                AudioOrigin::Recording => None,
            },
        };
        let (draft, blob) = match origin {
            AudioOrigin::File { .. } => mneme_memory::build_source_with_provenance(
                record,
                revision,
                self.scope(),
                options,
                mneme_memory::SourceProvenance {
                    acquisition: mneme_core::Acquisition::Imported,
                    derived_from: None,
                    media_extent: Some(extent),
                    media_transform: None,
                    media_frame: None,
                    ink_inventory: None,
                    correction: None,
                },
            )?,
            AudioOrigin::Recording => mneme_memory::build_captured_source(
                record,
                revision,
                self.scope(),
                options,
                extent,
            )?,
        };
        mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
            .commit_at_base(
                mneme_memory::Batch {
                    actor: self.actor().to_owned(),
                    scope: self.scope().clone(),
                    idempotency_key: seed,
                    records: vec![draft],
                    source_blobs: vec![blob],
                    publications: Vec::new(),
                },
                base,
            )
            .map_err(super::stale_as_conflict)?;
        Ok(mneme_core::SourcePin::new(record, revision))
    }
}

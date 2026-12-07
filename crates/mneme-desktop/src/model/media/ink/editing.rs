use super::*;

/// Enough information to finish a lost source commit or note publication,
/// without sliding an old citation or overwriting an independently edited note.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Staged {
    version: u32,
    note: String,
    base: String,
    embedded: String,
    note_digest: String,
    drawing: mneme_notes::ink::Document,
}

#[derive(serde::Serialize)]
struct StageRef<'a> {
    version: u32,
    note: String,
    base: String,
    embedded: String,
    note_digest: String,
    drawing: &'a mneme_notes::ink::Document,
}

#[derive(Clone, Debug)]
pub struct Recovery {
    pub candidate: crate::model::views::persistence::DraftCandidate,
    pub strokes: usize,
}

#[derive(Clone, Debug)]
pub struct Saved {
    pub capture: mneme_core::SourcePin,
    pub note_updated: bool,
    pub message: String,
}

/// An edit staged for publication: its idempotency seed, the revision it
/// publishes, and the source's current revision.
struct Pending {
    seed: String,
    next: mneme_core::SourcePin,
    current: mneme_core::RevisionId,
}

#[derive(Debug)]
pub struct Session {
    pub note: mneme_core::RecordId,
    pub pin: mneme_core::SourcePin,
    pub editor: mneme_notes::ink::Editor,
    embedded: mneme_core::SourcePin,
    note_digest: mneme_core::ContentDigest,
    drafts: crate::model::views::persistence::DraftStore,
    staged: Option<crate::model::views::persistence::DraftCandidate>,
}

impl Session {
    pub fn open(
        vault: &crate::notes::Vault,
        note: mneme_core::RecordId,
        pin: mneme_core::SourcePin,
    ) -> Result<Self, crate::model::UiError> {
        let drawing = vault.ink_document(pin)?;
        let controller = vault.open_note(note)?;
        ensure_note_editable(&controller, pin)?;
        Self::assemble(vault, note, pin, drawing, &controller)
    }

    fn assemble(
        vault: &crate::notes::Vault,
        note: mneme_core::RecordId,
        pin: mneme_core::SourcePin,
        drawing: mneme_notes::ink::Document,
        controller: &crate::model::WorkspaceController,
    ) -> Result<Self, crate::model::UiError> {
        Ok(Self {
            note,
            pin,
            embedded: pin,
            note_digest: mneme_core::ContentDigest::of_source_bytes(
                controller.state().source.as_bytes(),
            ),
            editor: mneme_notes::ink::Editor::new(drawing).map_err(crate::model::UiError::State)?,
            drafts: crate::model::views::persistence::DraftStore::new(vault.root()),
            staged: None,
        })
    }

    pub fn recoveries(
        &self,
        vault: &crate::notes::Vault,
    ) -> Result<Vec<Recovery>, crate::model::UiError> {
        vault.ink_document(self.pin)?;
        let inventory = self.drafts.discover(self.pin.source());
        if !inventory.complete {
            return Err(crate::model::UiError::State(format!(
                "ink recovery inventory incomplete: {}",
                inventory.diagnostics.join("; ")
            )));
        }
        let mut recoveries = Vec::with_capacity(inventory.candidates.len());
        for candidate in inventory.candidates {
            let stored = self.drafts.read_candidate(&candidate)?;
            let edit: Staged = serde_json::from_str(&stored.source)?;
            if edit.version != 1 || edit.note != self.note.to_hex() {
                continue;
            }
            edit.drawing
                .validate()
                .map_err(crate::model::UiError::State)?;
            if parse_target(&edit.base)
                .map_err(crate::model::UiError::State)?
                .source()
                != self.pin.source()
            {
                return Err(crate::model::UiError::State(
                    "recovery names another ink source".to_owned(),
                ));
            }
            let strokes = edit
                .drawing
                .pages
                .iter()
                .flat_map(|page| &page.layers)
                .map(|layer| layer.strokes.len())
                .sum();
            recoveries.push(Recovery { candidate, strokes });
        }
        Ok(recoveries)
    }

    /// Copy an explicitly selected artifact into this session before attempting
    /// publication. Another editor's artifact is never removed or overwritten.
    pub fn recover(
        &mut self,
        vault: &crate::notes::Vault,
        candidate: &crate::model::views::persistence::DraftCandidate,
    ) -> Result<Saved, crate::model::UiError> {
        let edit = self.read_recovery(vault, candidate)?;
        let note_digest = source_digest(&edit.note_digest).map_err(crate::model::UiError::State)?;
        self.editor =
            mneme_notes::ink::Editor::new(edit.drawing).map_err(crate::model::UiError::State)?;
        self.pin = parse_target(&edit.base).map_err(crate::model::UiError::State)?;
        self.embedded = parse_target(&edit.embedded).map_err(crate::model::UiError::State)?;
        self.note_digest = note_digest;
        self.save(vault)
    }

    /// A diverged editor cannot overwrite the winner. An explicit recovery as
    /// another note keeps every finalized stroke editable instead of trapping
    /// it forever behind the conflicting source revision.
    pub fn recover_as_copy(
        &self,
        vault: &crate::notes::Vault,
        candidate: &crate::model::views::persistence::DraftCandidate,
    ) -> Result<Note, crate::model::UiError> {
        let edit = self.read_recovery(vault, candidate)?;
        let parent = parse_target(&edit.base).map_err(crate::model::UiError::State)?;
        vault.import_ink_from(
            &edit.drawing,
            "Recovered ink",
            mneme_core::Acquisition::Authored,
            Some(parent),
        )
    }

    fn read_recovery(
        &self,
        vault: &crate::notes::Vault,
        candidate: &crate::model::views::persistence::DraftCandidate,
    ) -> Result<Staged, crate::model::UiError> {
        self.revalidate(vault)?;
        if candidate.draft.document != self.pin.source() {
            return Err(crate::model::UiError::Denied);
        }
        let stored = self.drafts.read_candidate(candidate)?;
        let edit: Staged = serde_json::from_str(&stored.source)?;
        let base = parse_target(&edit.base).map_err(crate::model::UiError::State)?;
        let embedded = parse_target(&edit.embedded).map_err(crate::model::UiError::State)?;
        if edit.version != 1
            || edit.note != self.note.to_hex()
            || base.source() != self.pin.source()
            || embedded.source() != base.source()
            || edit.drawing.id != self.editor.document().id
        {
            return Err(crate::model::UiError::Denied);
        }
        edit.drawing
            .validate()
            .map_err(crate::model::UiError::State)?;
        Ok(edit)
    }

    pub fn apply(
        &mut self,
        vault: &crate::notes::Vault,
        change: mneme_notes::ink::Change,
    ) -> Result<Saved, crate::model::UiError> {
        if let mneme_notes::ink::Change::Add { stroke, .. } = &change
            && stroke.input == mneme_notes::ink::Input::Stylus
        {
            let observed = mneme_notes::ink::Capabilities {
                has_stylus: true,
                has_pressure: stroke
                    .samples
                    .iter()
                    .any(|sample| sample.pressure.is_some()),
                has_tilt: stroke
                    .samples
                    .iter()
                    .any(|sample| sample.tilt_x.is_some() || sample.tilt_y.is_some()),
            };
            self.transition(|editor| editor.observe_capabilities(observed))
                .map_err(crate::model::UiError::State)?;
        }
        self.transition(|editor| editor.apply(change))
            .map_err(crate::model::UiError::State)?;
        self.save(vault)
    }

    /// Run one pure editor transition: the editor is handed over for the call
    /// and its successor stored before the outcome is examined.
    fn transition<T>(
        &mut self,
        step: impl FnOnce(mneme_notes::ink::Editor) -> (mneme_notes::ink::Editor, T),
    ) -> T {
        let (editor, outcome) = step(std::mem::take(&mut self.editor));
        self.editor = editor;
        outcome
    }

    pub fn undo(
        &mut self,
        vault: &crate::notes::Vault,
    ) -> Result<Option<Saved>, crate::model::UiError> {
        if self.transition(mneme_notes::ink::Editor::undo) {
            self.save(vault).map(Some)
        } else {
            Ok(None)
        }
    }

    pub fn redo(
        &mut self,
        vault: &crate::notes::Vault,
    ) -> Result<Option<Saved>, crate::model::UiError> {
        if self.transition(mneme_notes::ink::Editor::redo) {
            self.save(vault).map(Some)
        } else {
            Ok(None)
        }
    }

    /// Explicitly adopt the newest saved original while retaining all unrelated
    /// current note text. Never invoked automatically after a note conflict.
    pub fn link_latest(
        &mut self,
        vault: &crate::notes::Vault,
    ) -> Result<Saved, crate::model::UiError> {
        let latest = vault.latest_ink(self.pin.source())?;
        let drawing = vault.ink_document(latest)?;
        let controller = vault.open_note(self.note)?;
        if controller.state().draft.is_some() || controller.state().unavailable.is_some() {
            return Err(crate::model::UiError::Conflict(
                "the note has a draft or is unavailable".to_owned(),
            ));
        }
        let references = mneme_notes::linking::media::references(&controller.state().source);
        let embedded = references
            .iter()
            .filter(|reference| reference.source == latest.source())
            .collect::<Vec<_>>();
        let [embedded] = embedded.as_slice() else {
            return Err(crate::model::UiError::Conflict("the current note must name exactly one revision of this ink source before linking the newest saved original".to_owned()));
        };
        self.embedded = mneme_core::SourcePin::new(embedded.source, embedded.revision);
        self.note_digest =
            mneme_core::ContentDigest::of_source_bytes(controller.state().source.as_bytes());
        self.pin = latest;
        self.publish_note(vault)?;
        self.editor =
            mneme_notes::ink::Editor::new(drawing).map_err(crate::model::UiError::State)?;
        Ok(Saved { capture: latest, note_updated: true, message: "Explicitly linked the newest saved ink; unrelated note text and prior citations are unchanged.".to_owned() })
    }

    /// Stage every finalized gesture under existing session-owned, retention-
    /// registered custody before attempting its immutable source revision.
    pub fn save(&mut self, vault: &crate::notes::Vault) -> Result<Saved, crate::model::UiError> {
        let bytes = encode(self.editor.document()).map_err(crate::model::UiError::State)?;
        // A forgotten note cannot leave a live drawing session capable of
        // publishing another original through its formerly open canvas.
        let note = vault.open_note(self.note)?;
        if note.state().unavailable.is_some() || note.state().scope != *vault.scope() {
            return Err(crate::model::UiError::Denied);
        }
        let mut workspace = vault.open_workspace_handle()?;
        let view =
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
        let source = view.source_at(self.pin.source(), self.pin.revision())?;
        if source.record.scope != *vault.scope()
            || !matches!(
                view.source_status_for(&source)?,
                mneme_memory::SourceStatus::Retained(_)
            )
        {
            return Err(crate::model::UiError::Denied);
        }
        let Pending {
            seed,
            next,
            current,
        } = self.stage(&bytes, note.state().generation, &workspace, &view)?;
        let is_unchanged = vault.ink_original(self.pin)? == bytes;
        if !is_unchanged && current != next.revision() {
            let (record, blob) = drafts(
                super::Revision {
                    pin: next,
                    predecessor: Some(self.pin.revision()),
                },
                vault.scope(),
                self.editor.document(),
                &bytes,
                (mneme_core::Acquisition::Authored, source.derived_from),
            )?;
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
                .commit_at_base(
                    mneme_memory::Batch {
                        actor: vault.actor().to_owned(),
                        scope: vault.scope().clone(),
                        idempotency_key: seed,
                        records: vec![record],
                        source_blobs: vec![blob],
                        publications: Vec::new(),
                    },
                    view.revision(),
                )?;
        }
        if !is_unchanged {
            self.pin = next;
        }
        // Source visibility can succeed independently of the ordinary note save.
        // Keep the journal until both succeeded, and name the saved pin on error.
        let result = self.publish_note(vault);
        let is_note_updated = result.is_ok();
        let message = match result {
            Ok(()) => self.finish_saved(&workspace)?,
            Err(error) => format!(
                "ink saved at {}; note link not updated: {error}. Recovery retained; old citations still open their original revision.",
                target(self.pin)
            ),
        };
        Ok(Saved {
            capture: self.pin,
            note_updated: is_note_updated,
            message,
        })
    }

    /// Stage the edit's bytes as a recovery draft before publishing them, and
    /// refuse when another editor saved this ink first.
    fn stage(
        &mut self,
        bytes: &[u8],
        generation: u64,
        workspace: &mneme_store::Workspace,
        view: &mneme_memory::View,
    ) -> Result<Pending, crate::model::UiError> {
        let seed = self.stage_seed(bytes);
        let next = self.stage_next_pin(&seed)?;
        let stored = self.stage_ref();
        let draft = self.stage_draft(&seed, view, &stored)?;
        self.staged = Some(self.drafts.save(workspace, generation, &draft)?);
        let current = self.ensure_stage_current(view, next)?;
        Ok(Pending {
            seed,
            next,
            current,
        })
    }

    fn stage_seed(&self, bytes: &[u8]) -> String {
        let digest = mneme_core::ContentDigest::of_source_bytes(bytes);
        format!(
            "ink-edit:{}:{}:{}",
            self.pin.source().to_hex(),
            self.pin.revision().to_hex(),
            digest.to_hex()
        )
    }

    fn stage_next_pin(&self, seed: &str) -> Result<mneme_core::SourcePin, crate::model::UiError> {
        Ok(mneme_core::SourcePin::new(
            self.pin.source(),
            crate::model::derived_revision_id(seed)?,
        ))
    }

    fn stage_ref(&self) -> StageRef<'_> {
        StageRef {
            version: 1,
            note: self.note.to_hex(),
            base: target(self.pin),
            embedded: target(self.embedded),
            note_digest: self.note_digest.to_hex(),
            drawing: self.editor.document(),
        }
    }

    fn stage_draft(
        &self,
        seed: &str,
        view: &mneme_memory::View,
        stored: &StageRef<'_>,
    ) -> Result<crate::model::views::persistence::Draft, crate::model::UiError> {
        Ok(crate::model::views::persistence::Draft {
            document: self.pin.source(),
            path: format!("{}.ink", self.pin.source().to_hex()),
            title: None,
            base_revision: view.revision(),
            source: serde_json::to_string(stored)?,
            idempotency_key: seed.to_owned(),
        })
    }

    fn ensure_stage_current(
        &self,
        view: &mneme_memory::View,
        next: mneme_core::SourcePin,
    ) -> Result<mneme_core::RevisionId, crate::model::UiError> {
        let current = view.current_source_revision(self.pin.source())?;
        if current != self.pin.revision() && current != next.revision() {
            return Err(crate::model::UiError::Conflict("another editor saved this ink; finalized gestures are staged for explicit recovery, not merged over it".to_owned()));
        }
        Ok(current)
    }

    /// Release the recovery draft once the source and the note link both
    /// saved, and describe the save.
    fn finish_saved(
        &mut self,
        workspace: &mneme_store::Workspace,
    ) -> Result<String, crate::model::UiError> {
        if let Some(candidate) = self.staged.take() {
            let generation = workspace.eligibility_generation()?;
            self.drafts.remove(workspace, generation, &candidate)?;
        }
        Ok(format!(
            "saved {} · prior recognition maps remain on their exact old revisions",
            target(self.pin)
        ))
    }

    /// Read-only eligibility fence for a long-lived native surface. Ordinary
    /// note edits do not redirect its exact source pin; forgetting either
    /// owner invalidates the surface and its pending input.
    pub fn revalidate(&self, vault: &crate::notes::Vault) -> Result<(), crate::model::UiError> {
        vault.ink_document(self.pin)?;
        let note = vault.open_note(self.note)?;
        if note.state().unavailable.is_some() || note.state().scope != *vault.scope() {
            return Err(crate::model::UiError::Denied);
        }
        Ok(())
    }

    fn publish_note(&mut self, vault: &crate::notes::Vault) -> Result<(), crate::model::UiError> {
        let mut controller = vault.open_note(self.note)?;
        if controller.state().unavailable.is_some() || controller.state().draft.is_some() {
            return Err(crate::model::UiError::Conflict(
                "the note has an unsaved or unavailable draft".to_owned(),
            ));
        }
        let source = &controller.state().source;
        if self.embedded == self.pin {
            return Ok(());
        }
        let old = target(self.embedded);
        let new = target(self.pin);
        let references = mneme_notes::linking::media::references(source);
        if references.iter().any(|reference| reference.names(self.pin))
            && !references
                .iter()
                .any(|reference| reference.names(self.embedded))
        {
            self.embedded = self.pin;
            self.note_digest = mneme_core::ContentDigest::of_source_bytes(source.as_bytes());
            return Ok(());
        }
        if mneme_core::ContentDigest::of_source_bytes(source.as_bytes()) != self.note_digest
            || !references
                .iter()
                .any(|reference| reference.names(self.embedded))
        {
            return Err(crate::model::UiError::Conflict(
                "note content changed independently; embed the saved target explicitly".to_owned(),
            ));
        }
        let format = mneme_notes::Format::of_path(&controller.state().path);
        let updated = replace_embeds(source, format, &old, &new).ok_or_else(|| {
            crate::model::UiError::Conflict(
                "the note has no editable ink embed; exact citations were not redirected"
                    .to_owned(),
            )
        })?;
        controller.set_draft(updated)?;
        controller.save_draft()?;
        self.embedded = self.pin;
        self.note_digest =
            mneme_core::ContentDigest::of_source_bytes(controller.state().source.as_bytes());
        Ok(())
    }
}

fn ensure_note_editable(
    controller: &crate::model::WorkspaceController,
    pin: mneme_core::SourcePin,
) -> Result<(), crate::model::UiError> {
    if controller.state().unavailable.is_some() || controller.state().draft.is_some() {
        return Err(crate::model::UiError::Conflict(
            "save or discard the note's draft before editing its ink".to_owned(),
        ));
    }
    let references = mneme_notes::linking::media::references(&controller.state().source);
    if !references
        .iter()
        .any(|reference| reference.source == pin.source())
    {
        return Err(crate::model::UiError::Conflict(
            "the note does not reference this ink source".to_owned(),
        ));
    }
    Ok(())
}

/// Bytes in a SHA-256 digest.
const DIGEST_BYTES: usize = 32;
/// Hexadecimal digits that spell one byte.
const DIGITS_PER_BYTE: usize = 2;
/// The radix of hexadecimal digits.
const HEX_RADIX: u32 = 16;

/// A note's raw source-bytes digest from the lowercase hexadecimal form a
/// staged recovery recorded.
fn source_digest(text: &str) -> Result<mneme_core::ContentDigest, String> {
    let digits = text.as_bytes();
    let is_lower_hex = digits
        .iter()
        .all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f'));
    if digits.len() != DIGEST_BYTES.saturating_mul(DIGITS_PER_BYTE) || !is_lower_hex {
        return Err("the recovery's note digest is not a lowercase SHA-256".to_owned());
    }
    let mut bytes = [0_u8; DIGEST_BYTES];
    for (byte, pair) in bytes
        .iter_mut()
        .zip(digits.as_chunks::<DIGITS_PER_BYTE>().0)
    {
        let pair = std::str::from_utf8(pair).map_err(|error| error.to_string())?;
        *byte = u8::from_str_radix(pair, HEX_RADIX).map_err(|error| error.to_string())?;
    }
    mneme_core::ContentDigest::from_parts(
        mneme_core::HashAlgorithm::Sha256,
        mneme_core::EncodingProfile::RawBytesV1,
        mneme_core::ValueBoundary::SourceBytes,
        bytes,
    )
    .map_err(str::to_owned)
}

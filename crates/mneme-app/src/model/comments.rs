//! Comments about notes: the comments of one note, the comments that wait for
//! the reader, and committing comments, replies, resolutions and the reader's
//! decision on a waiting comment. A comment never edits the note it is about;
//! every change here is a comment record committed at the revision it read.

/// The comments of one note, read at one workspace revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Discussion {
    pub document: mneme_core::RecordId,
    pub revision: mneme_core::WorkspaceRevisionId,
    pub threads: Vec<mneme_notes::linking::comments::Thread>,
}

/// A comment that waits for the reader, with the note it is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub document: mneme_core::RecordId,
    pub entry: mneme_notes::linking::comments::Entry,
}

/// The comment records among `records`, each with the note it is about. A
/// record that does not parse, or has a status this build does not know, is
/// left out.
pub fn entries_of(
    records: &[&mneme_core::RecordEnvelope],
) -> Vec<(mneme_core::RecordId, mneme_notes::linking::comments::Entry)> {
    records
        .iter()
        .filter(|record| record.kind == mneme_core::RecordKind::Comment)
        .filter_map(|record| mneme_memory::CommentView::parse((*record).clone()).ok())
        .filter_map(|view| {
            let status = mneme_notes::linking::comments::Status::parse(&view.status)?;
            let entry = mneme_notes::linking::comments::Entry {
                id: view.record.record_id,
                actor: view.actor.clone(),
                text: view.text.clone(),
                source: view.source_revision,
                source_pin: view.source_pin,
                block: view.block.clone(),
                reply_to: view.reply_to,
                resolves: view.resolves,
                mentions: view.mentions.iter().cloned().collect(),
                status,
                at_nanos: view.record.recorded.at().nanos(),
            };
            Some((view.document, entry))
        })
        .collect()
}

/// The comments among `records` that wait for the reader, oldest first.
pub fn waiting_of(records: &[&mneme_core::RecordEnvelope]) -> Vec<Waiting> {
    let entries = entries_of(records);
    let documents: std::collections::BTreeMap<mneme_core::RecordId, mneme_core::RecordId> = entries
        .iter()
        .map(|(document, entry)| (entry.id, *document))
        .collect();
    let waiting: Vec<mneme_notes::linking::comments::Entry> =
        entries.into_iter().map(|(_, entry)| entry).collect();
    mneme_notes::linking::comments::waiting(&waiting)
        .into_iter()
        .filter_map(|entry| {
            Some(Waiting {
                document: *documents.get(&entry.id)?,
                entry,
            })
        })
        .collect()
}

/// The scope's records of `workspace` at its current revision.
fn scope_records(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<Vec<mneme_core::RecordEnvelope>, super::UiError> {
    let memory = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    let view = memory.view()?;
    Ok(view
        .snapshot()
        .records
        .iter()
        .filter(|record| record.scope == *scope)
        .cloned()
        .collect())
}

impl crate::notes::Vault {
    /// The comments of `document`, in threads.
    pub fn comments(&self, document: mneme_core::RecordId) -> Result<Discussion, super::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let revision = workspace.current_revision()?;
        let current = super::document_source_pin_at(&workspace, document, revision)?
            .ok_or(super::UiError::Denied)?;
        let records = scope_records(&mut workspace, self.scope())?;
        let borrowed: Vec<&mneme_core::RecordEnvelope> = records.iter().collect();
        let entries: Vec<mneme_notes::linking::comments::Entry> = entries_of(&borrowed)
            .into_iter()
            .filter(|(note, _)| *note == document)
            .map(|(_, entry)| entry)
            .collect();
        Ok(Discussion {
            document,
            revision,
            threads: mneme_notes::linking::comments::threads(&entries, current.revision),
        })
    }

    /// Write a comment about the committed text of `document`, or a reply to
    /// the open comment `reply_to` of that note.
    pub fn add_comment(
        &self,
        document: mneme_core::RecordId,
        text: &str,
        reply_to: Option<mneme_core::RecordId>,
    ) -> Result<String, super::UiError> {
        let text =
            mneme_notes::linking::comments::check_text(text).map_err(super::UiError::State)?;
        let mentions = mneme_notes::linking::comments::mentions(&text);
        let mut workspace = self.open_workspace_handle()?;
        let revision = workspace.current_revision()?;
        let pin = super::document_source_pin_at(&workspace, document, revision)?
            .ok_or(super::UiError::Denied)?;
        if let Some(parent) = reply_to {
            let records = scope_records(&mut workspace, self.scope())?;
            let borrowed: Vec<&mneme_core::RecordEnvelope> = records.iter().collect();
            let is_open_here = entries_of(&borrowed).iter().any(|(note, entry)| {
                *note == document
                    && entry.id == parent
                    && entry.status == mneme_notes::linking::comments::Status::Open
            });
            if !is_open_here {
                return Err(super::UiError::Conflict(
                    "the comment you reply to is no longer open on this note".to_owned(),
                ));
            }
        }
        let seed = format!(
            "comment:{}:{}:{}:{}",
            document.to_hex(),
            revision.to_hex(),
            self.actor(),
            mneme_core::ContentDigest::of_source_bytes(text.as_bytes()).to_hex()
        );
        let names: Vec<&str> = mentions.iter().map(String::as_str).collect();
        let draft = mneme_memory::build_comment(
            super::derived_record_id(&seed)?,
            super::derived_revision_id(&seed)?,
            self.scope(),
            mneme_memory::CommentOptions {
                actor: self.actor(),
                document,
                source_revision: pin.source,
                source_pin: pin.revision,
                span: None,
                block: None,
                text: &text,
                reply_to,
                mentions: &names,
                status: mneme_notes::linking::comments::Status::Open.symbol(),
                resolves: None,
            },
        );
        self.commit_comment(&mut workspace, seed, draft, revision)?;
        Ok(if reply_to.is_some() {
            "replied to the comment".to_owned()
        } else {
            "commented on the note".to_owned()
        })
    }

    /// Resolve the open comment `comment` with a later comment that names it.
    pub fn resolve_comment(&self, comment: mneme_core::RecordId) -> Result<String, super::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let revision = workspace.current_revision()?;
        let records = scope_records(&mut workspace, self.scope())?;
        let borrowed: Vec<&mneme_core::RecordEnvelope> = records.iter().collect();
        let pairs = entries_of(&borrowed);
        let Some((document, entry)) = pairs
            .iter()
            .find(|(_, entry)| {
                entry.id == comment && entry.status == mneme_notes::linking::comments::Status::Open
            })
            .cloned()
        else {
            return Err(super::UiError::Conflict(
                "the comment is no longer open".to_owned(),
            ));
        };
        let entries: Vec<mneme_notes::linking::comments::Entry> =
            pairs.into_iter().map(|(_, entry)| entry).collect();
        if mneme_notes::linking::comments::is_resolved(&entries, comment) {
            return Err(super::UiError::Conflict(
                "the comment is already resolved".to_owned(),
            ));
        }
        let seed = format!(
            "comment-resolution:{}:{}:{}",
            comment.to_hex(),
            revision.to_hex(),
            self.actor()
        );
        let draft = mneme_memory::build_comment(
            super::derived_record_id(&seed)?,
            super::derived_revision_id(&seed)?,
            self.scope(),
            mneme_memory::CommentOptions {
                actor: self.actor(),
                document,
                source_revision: entry.source,
                source_pin: entry.source_pin.ok_or_else(|| {
                    super::UiError::State("the comment names no source revision".to_owned())
                })?,
                span: None,
                block: None,
                text: "resolved",
                reply_to: None,
                mentions: &[],
                status: mneme_notes::linking::comments::Status::Resolved.symbol(),
                resolves: Some(comment),
            },
        );
        self.commit_comment(&mut workspace, seed, draft, revision)?;
        Ok("resolved the comment".to_owned())
    }

    /// Accept a comment that waits for the reader, which then shows beside its
    /// note or, for a resolution, resolves the comment it names; or dismiss
    /// it, which keeps the record but never shows it.
    pub fn decide_comment(
        &self,
        comment: mneme_core::RecordId,
        decision: mneme_notes::linking::comments::Decision,
    ) -> Result<String, super::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let revision = workspace.current_revision()?;
        let records = scope_records(&mut workspace, self.scope())?;
        let Some(view) = records
            .into_iter()
            .filter(|record| record.record_id == comment)
            .find_map(|record| mneme_memory::CommentView::parse(record).ok())
            .filter(|view| {
                view.status == mneme_notes::linking::comments::Status::Proposed.symbol()
            })
        else {
            return Err(super::UiError::Conflict(
                "the comment no longer waits for a decision".to_owned(),
            ));
        };
        let status = mneme_notes::linking::comments::Status::decided(decision, view.resolves);
        let seed = format!(
            "comment-decision:{}:{}:{}",
            comment.to_hex(),
            revision.to_hex(),
            status.symbol()
        );
        let names: Vec<&str> = view.mentions.iter().map(String::as_str).collect();
        let mut draft = mneme_memory::build_comment(
            comment,
            super::derived_revision_id(&seed)?,
            self.scope(),
            mneme_memory::CommentOptions {
                actor: &view.actor,
                document: view.document,
                source_revision: view.source_revision,
                source_pin: view.source_pin.ok_or_else(|| {
                    super::UiError::State("the comment names no source revision".to_owned())
                })?,
                span: view.span,
                block: view.block.as_deref(),
                text: &view.text,
                reply_to: view.reply_to,
                mentions: &names,
                status: status.symbol(),
                resolves: view.resolves,
            },
        );
        draft.predecessor = Some(view.record.revision_id);
        self.commit_comment(&mut workspace, seed, draft, revision)?;
        Ok(match decision {
            mneme_notes::linking::comments::Decision::Accept => {
                format!("accepted the comment from {}", view.actor)
            }
            mneme_notes::linking::comments::Decision::Dismiss => {
                format!("dismissed the comment from {}", view.actor)
            }
        })
    }

    /// Commit one comment record as the reader, at the revision it was built
    /// from, so a concurrent change refuses it instead of overwriting.
    fn commit_comment(
        &self,
        workspace: &mut mneme_store::Workspace,
        key: String,
        draft: mneme_store::RecordDraft,
        base: mneme_core::WorkspaceRevisionId,
    ) -> Result<(), super::UiError> {
        mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator)
            .commit_at_base(
                mneme_memory::Batch {
                    actor: self.actor().to_owned(),
                    scope: self.scope().clone(),
                    idempotency_key: key,
                    records: vec![draft],
                    source_blobs: Vec::new(),
                    publications: Vec::new(),
                },
                base,
            )
            .map(|_| ())
            .map_err(super::UiError::from)
    }
}

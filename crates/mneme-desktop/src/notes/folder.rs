//! The adapter between a folder of note files and its vault.
//!
//! A walk lists the note files under the working tree with the digest of their
//! bytes. A file whose size and modification time match the previous walk keeps
//! its digest without being read again, so a periodic walk of an unchanged
//! folder reads only directory entries. Hidden directories and files, the
//! workspace's own `.mneme` among them, are never walked.
//!
//! A copy a file-sync tool left beside a note is not imported: a sync reports
//! it with how it differs from the note, and [`super::Vault::settle_conflict`]
//! keeps one version or both.

pub mod merge;
pub(super) mod protection;

/// Directories one walk enters at most.
const DIRECTORY_LIMIT: usize = 100_000;

/// Conflicts one sync compares with their note at most; later ones are listed
/// with the reason they were not compared.
const CONFLICT_COMPARE_LIMIT: usize = 20;

/// Names a kept copy tries before the rename is refused.
const KEPT_NAME_ATTEMPTS: u32 = 100;

/// The note files one walk found, kept so the next walk reads only the files
/// whose size or modification time changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scan {
    files: std::collections::BTreeMap<String, Scanned>,
    /// Files whose import failed, with the bytes that failed and why, so an
    /// unchanged file is not imported again on every walk but is still
    /// reported.
    refused: std::collections::BTreeMap<String, Refusal>,
}

/// Why one file's import failed, kept with the digest of the bytes that failed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Refusal {
    digest: mneme_core::ContentDigest,
    reason: String,
}

/// What one walk knows about one note file.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Scanned {
    size: u64,
    modified: Option<std::time::SystemTime>,
    digest: mneme_core::ContentDigest,
}

impl Scan {
    /// A scan that knows no file, so the next walk reads every note file.
    pub fn empty() -> Scan {
        Scan {
            files: std::collections::BTreeMap::new(),
            refused: std::collections::BTreeMap::new(),
        }
    }

    /// The note files in path order, as the core compares them.
    pub fn found(&self) -> Vec<mneme_notes::vault::scan::Found> {
        self.files
            .iter()
            .map(|(path, scanned)| mneme_notes::vault::scan::Found {
                path: path.clone(),
                digest: scanned.digest,
            })
            .collect()
    }

    /// How many note files the walk found.
    #[allow(unknown_lints, usize_in_public_api)] // a count of collection entries
    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    /// Whether the import of `path` failed for the bytes it holds now.
    pub(crate) fn is_refused(&self, path: &str) -> bool {
        match (self.refused.get(path), self.files.get(path)) {
            (Some(refused), Some(scanned)) => refused.digest == scanned.digest,
            (Some(_), None) | (None, Some(_)) | (None, None) => false,
        }
    }

    /// The files whose import failed for the bytes they hold now, with the
    /// reason, in path order.
    pub(crate) fn refusals(&self) -> Vec<(String, String)> {
        self.refused
            .iter()
            .filter(|(path, _)| self.is_refused(path))
            .map(|(path, refused)| (path.clone(), refused.reason.clone()))
            .collect()
    }

    /// This scan, remembering that the import of `path` failed for `reason`.
    pub(crate) fn refusing(mut self, path: &str, reason: &str) -> Scan {
        if let Some(scanned) = self.files.get(path) {
            self.refused.insert(
                path.to_owned(),
                Refusal {
                    digest: scanned.digest,
                    reason: reason.to_owned(),
                },
            );
        }
        self
    }
}

/// What one sync of a folder vault did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The walk to start the next sync from.
    pub scan: Scan,
    /// Notes created from new files.
    #[allow(unknown_lints, usize_in_public_api)] // a count of imported files
    pub added: usize,
    /// Notes updated from changed files.
    #[allow(unknown_lints, usize_in_public_api)] // a count of imported files
    pub changed: usize,
    /// Committed notes whose working files were not found.
    pub missing: Vec<MissingFile>,
    /// Files this sync tried to import and could not, with the reason.
    pub failed: Vec<(String, String)>,
    /// Files not tried again because their bytes are the ones whose import
    /// failed before, with that reason: reported until they change.
    pub refused: Vec<(String, String)>,
    /// Copies a file-sync tool left beside notes, in path order: not imported.
    pub conflicts: Vec<Conflicted>,
    /// Conflict copies that merged cleanly via three-way Merkle-ancestor merge.
    pub merged: Vec<merge::AutoMerged>,
}

/// A copy a file-sync tool left beside a note, and how it differs from the
/// note's committed source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflicted {
    pub conflict: mneme_notes::vault::sync::Conflict,
    /// The note's committed lines against the copy's, or why they were not
    /// compared.
    pub comparison: Result<Vec<mneme_notes::vault::sync::Line>, String>,
    /// Structured three-way hunk conflicts when a retained, non-forgotten
    /// ancestor existed and overlapping hunks remain.
    pub three_way: Option<merge::ThreeWayConflict>,
    /// Why three-way merge fell back to two-way conflict review when
    /// `three_way` is absent.
    pub merge_fallback: Option<merge::MergeFallback>,
    review: Option<ConflictReview>,
}

/// A decision token for the two versions that produced a comparison. It can
/// only be issued by a folder sync that read both sides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictReview {
    conflict: mneme_notes::vault::sync::Conflict,
    note: ReviewedNote,
    copy_digest: mneme_core::ContentDigest,
    three_way: Option<merge::ThreeWayConflict>,
}

/// A missing-file decision tied to one committed note, source and generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingFile {
    path: String,
    document: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
    source: mneme_doc::SourcePin,
    generation: u64,
}

impl MissingFile {
    /// The relative file path the reader saw in the Inbox.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The note that would be restored or forgotten, not the open editor.
    pub fn document(&self) -> mneme_core::RecordId {
        self.document
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ReviewedNote {
    document: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
    source: mneme_doc::SourcePin,
    digest: mneme_core::ContentDigest,
    generation: u64,
}

#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum EvaluatedConflict {
    AutoMerged(merge::AutoMerged),
    NeedsReview(Box<Conflicted>),
}

struct AutoMergeCommit<'a> {
    base_revision: mneme_core::WorkspaceRevisionId,
    original: &'a mneme_doc::DocumentView,
    conflict: &'a mneme_notes::vault::sync::Conflict,
    current_digest: mneme_core::ContentDigest,
    copy_digest: mneme_core::ContentDigest,
    ancestor_revision: mneme_core::WorkspaceRevisionId,
    merged: &'a str,
    hunks_applied: u64,
}

impl Conflicted {
    /// Only compared copies can be settled.
    pub fn review(&self) -> Option<&ConflictReview> {
        self.review.as_ref()
    }
}

impl ConflictReview {
    /// The path the sync tool gave the other version.
    pub fn copy(&self) -> &str {
        &self.conflict.copy
    }

    /// Structured three-way hunk conflicts attached to this review, if any.
    pub fn three_way(&self) -> Option<&merge::ThreeWayConflict> {
        self.three_way.as_ref()
    }
}

/// What to keep of a note and the copy a file-sync tool left beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum Resolution {
    /// Keep the note as it is and delete the copy.
    KeepCurrent,
    /// Replace the note's text with the copy's, then delete the copy.
    UseOther,
    /// Keep the copy as a note of its own, renamed so the next sync imports it.
    KeepBoth,
    /// Commit resolved three-way merged text onto the note, then delete the copy.
    UseMerged(String),
}

impl Report {
    /// A status line for a sync that changed or found something, or `None`
    /// when the folder held exactly the committed notes.
    pub fn summary(&self) -> Option<String> {
        let mut parts = Vec::with_capacity(5);
        if self.added > 0 {
            parts.push(format!("{} new from the folder", self.added));
        }
        if self.changed > 0 {
            parts.push(format!("{} updated from the folder", self.changed));
        }
        if !self.merged.is_empty() {
            parts.push(format!("{} three-way merged", self.merged.len()));
        }
        if !self.missing.is_empty() {
            parts.push(format!("{} missing from the folder", self.missing.len()));
        }
        if let Some((path, reason)) = self.failed.first().or(self.refused.first()) {
            let unimported = self.failed.len().saturating_add(self.refused.len());
            parts.push(format!("{unimported} not imported ({path}: {reason})"));
        }
        (!parts.is_empty()).then(|| format!("notes: {}", parts.join(" · ")))
    }
}

/// Walk the working tree of the workspace at `root` for note files.
pub(crate) fn walk(root: &std::path::Path, previous: &Scan) -> Result<Scan, crate::model::UiError> {
    let working = mneme_store::payload::working_directory(root)?;
    let mut scan = Scan {
        files: std::collections::BTreeMap::new(),
        refused: previous.refused.clone(),
    };
    let mut pending = vec![(working, String::new())];
    let mut directories: usize = 0;
    while let Some((directory, prefix)) = pending.pop() {
        let entries = std::fs::read_dir(&directory)
            .map_err(|error| crate::model::UiError::Io(error.to_string()))?;
        for entry in entries {
            let entry = entry.map_err(|error| crate::model::UiError::Io(error.to_string()))?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let relative = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let file_type = entry
                .file_type()
                .map_err(|error| crate::model::UiError::Io(error.to_string()))?;
            if file_type.is_dir() {
                directories = directories.saturating_add(1);
                if directories > DIRECTORY_LIMIT {
                    return Err(crate::model::UiError::State(format!(
                        "the folder holds more than {DIRECTORY_LIMIT} directories"
                    )));
                }
                pending.push((entry.path(), relative));
                continue;
            }
            if !file_type.is_file() || !mneme_notes::vault::scan::is_note_file(&relative) {
                continue;
            }
            if scan.files.len() >= mneme_notes::vault::scan::SCAN_FILE_LIMIT {
                return Err(crate::model::UiError::State(
                    mneme_notes::vault::scan::Refusal::TooManyFiles.reason(),
                ));
            }
            if let Some(scanned) = scanned_file(root, &entry, &relative, previous) {
                scan.files.insert(relative, scanned);
            }
        }
    }
    let files = &scan.files;
    scan.refused.retain(|path, _| files.contains_key(path));
    Ok(scan)
}

/// One note file's size, modification time and digest, reusing the previous
/// digest when neither size nor time changed. A file that vanished or cannot be
/// read as a working file is left out.
fn scanned_file(
    root: &std::path::Path,
    entry: &std::fs::DirEntry,
    relative: &str,
    previous: &Scan,
) -> Option<Scanned> {
    let metadata = entry.metadata().ok()?;
    let size = metadata.len();
    let modified = metadata.modified().ok();
    if let Some(known) = previous.files.get(relative)
        && known.size == size
        && modified.is_some()
        && known.modified == modified
    {
        return Some(known.clone());
    }
    let bytes = mneme_store::payload::read_working_file(root, relative).ok()??;
    Some(Scanned {
        size,
        modified,
        digest: mneme_core::ContentDigest::of_source_bytes(&bytes),
    })
}

/// Decode a side of the comparison within the index's source bound.
fn review_text(bytes: Vec<u8>, path: &str) -> Result<String, crate::model::UiError> {
    if bytes.len() > mneme_notes::vault::INDEX_SOURCE_LIMIT {
        return Err(crate::model::UiError::State(format!(
            "{path} exceeds the source bound"
        )));
    }
    String::from_utf8(bytes)
        .map_err(|_| crate::model::UiError::State(format!("{path} is not UTF-8 text")))
}

fn io_error(error: &std::io::Error) -> crate::model::UiError {
    crate::model::UiError::Io(error.to_string())
}

/// Outcome of reviewing folder conflicts and missing files in one sync pass.
pub(super) struct FolderReview {
    pub(super) conflicts: Vec<Conflicted>,
    pub(super) missing: Vec<MissingFile>,
    pub(super) merged: Vec<merge::AutoMerged>,
}

impl super::Vault {
    pub(super) fn review_folder_changes(
        &self,
        plan: mneme_notes::vault::scan::Plan,
    ) -> Result<FolderReview, crate::model::UiError> {
        if plan.conflicts.is_empty() && plan.missing.is_empty() {
            return Ok(FolderReview {
                conflicts: Vec::new(),
                missing: Vec::new(),
                merged: Vec::new(),
            });
        }
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        let reads = mneme_doc::Documents::new(&mut workspace).current_reads()?;
        let missing = plan
            .missing
            .into_iter()
            .filter_map(|located| {
                let note = reads.document(located.document).ok()?;
                if note.record.scope != self.scope || note.path.as_ref() != Some(&located.path) {
                    return None;
                }
                Some(MissingFile {
                    path: located.path,
                    document: located.document,
                    revision: note.record.revision_id,
                    source: note.source,
                    generation: reads.eligibility_generation(),
                })
            })
            .collect();
        let (conflicts, merged) =
            self.resolve_or_compare_conflicts(&mut workspace, reads, plan.conflicts);
        Ok(FolderReview {
            conflicts,
            missing,
            merged,
        })
    }

    /// Restore the exact committed bytes, without writing a new ledger
    /// revision or overwriting a path that another editor has recreated.
    pub fn restore_missing_file(
        &self,
        reviewed: &MissingFile,
    ) -> Result<(), crate::model::UiError> {
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        let reads = mneme_doc::Documents::new(&mut workspace).current_reads()?;
        self.check_missing(&reads, reviewed)?;
        let source = reads.source_bytes(reviewed.document)?;
        // A commit (including rename) or forget cannot pass between this
        // revision check and publication. Never block an external file writer.
        let _guard = workspace.exclusive_sweep_lock()?;
        if workspace.current_revision()? != reads.revision() {
            return Err(missing_changed(&reviewed.path));
        }
        let path = mneme_store::payload::prepare_working_target(&self.root, &reviewed.path)?;
        if !mneme_store::payload::install_working_file(&path, &source)? {
            return Err(missing_changed(&reviewed.path));
        }
        Ok(())
    }

    /// Forget the reviewed note only while the file is still absent. An
    /// unsaved draft is not consent to erase the note or its derivatives.
    pub fn forget_missing_file(
        &self,
        reviewed: &MissingFile,
    ) -> Result<mneme_retention::Outcome, crate::model::UiError> {
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        let reads = mneme_doc::Documents::new(&mut workspace).current_reads()?;
        let inventory = crate::model::views::persistence::DraftStore::new(&self.root)
            .discover(reviewed.document);
        if !inventory.complete || !inventory.candidates.is_empty() {
            return Err(crate::model::UiError::State(
                "save or discard this note's drafts before forgetting it".to_owned(),
            ));
        }
        self.check_missing(&reads, reviewed)?;
        self.forget_note_version(
            &mut workspace,
            reviewed.document,
            reviewed.source,
            reads.revision(),
        )
    }

    fn check_missing(
        &self,
        reads: &mneme_doc::DocumentReads,
        reviewed: &MissingFile,
    ) -> Result<(), crate::model::UiError> {
        let note = self.conflict_note(reads, &reviewed.path)?;
        if note.record.record_id != reviewed.document
            || note.record.revision_id != reviewed.revision
            || note.source != reviewed.source
            || reads.eligibility_generation() != reviewed.generation
        {
            return Err(missing_changed(&reviewed.path));
        }
        match mneme_store::payload::inspect_working_file(&self.root, &reviewed.path)? {
            mneme_store::payload::WorkingEntry::Absent => Ok(()),
            mneme_store::payload::WorkingEntry::Regular(_)
            | mneme_store::payload::WorkingEntry::NotRegular => {
                Err(missing_changed(&reviewed.path))
            }
        }
    }

    /// Evaluate conflicts against committed history: non-overlapping concurrent
    /// edits with a retained, non-forgotten ancestor auto-merge cleanly in one
    /// atomic commit; overlapping edits carry structured hunk conflicts; copies
    /// without a safe ancestor fall back to two-way conflict review.
    fn resolve_or_compare_conflicts(
        &self,
        workspace: &mut mneme_store::Workspace,
        mut reads: mneme_doc::DocumentReads,
        conflicts: Vec<mneme_notes::vault::sync::Conflict>,
    ) -> (Vec<Conflicted>, Vec<merge::AutoMerged>) {
        let filtered: Vec<mneme_notes::vault::sync::Conflict> = conflicts
            .into_iter()
            .filter(|item| !mneme_notes::vault::templates::is_path(&item.original))
            .collect();
        let mut remaining = Vec::with_capacity(filtered.len());
        let mut merged = Vec::with_capacity(filtered.len().min(CONFLICT_COMPARE_LIMIT));
        let mut needs_refresh = false;
        for (position, conflict) in filtered.into_iter().enumerate() {
            if position >= CONFLICT_COMPARE_LIMIT {
                remaining.push(Conflicted {
                    conflict,
                    comparison: Err(format!(
                        "only the first {CONFLICT_COMPARE_LIMIT} conflicts are compared"
                    )),
                    three_way: None,
                    merge_fallback: None,
                    review: None,
                });
                continue;
            }
            if needs_refresh {
                match mneme_doc::Documents::new(workspace).current_reads() {
                    Ok(fresh) => {
                        reads = fresh;
                        needs_refresh = false;
                    }
                    Err(error) => {
                        remaining.push(Conflicted {
                            conflict,
                            comparison: Err(error.to_string()),
                            three_way: None,
                            merge_fallback: None,
                            review: None,
                        });
                        continue;
                    }
                }
            }
            match self.evaluate_conflict(workspace, &reads, &conflict) {
                Ok(EvaluatedConflict::AutoMerged(auto_merged)) => {
                    merged.push(auto_merged);
                    needs_refresh = true;
                }
                Ok(EvaluatedConflict::NeedsReview(conflicted)) => {
                    remaining.push(*conflicted);
                }
                Err(error) => {
                    // `save_source` may have advanced the ledger before a
                    // publication or cleanup failure; refresh `reads` so
                    // subsequent conflicts never compare against a stale head.
                    needs_refresh = true;
                    remaining.push(Conflicted {
                        conflict,
                        comparison: Err(error.to_string()),
                        three_way: None,
                        merge_fallback: None,
                        review: None,
                    });
                }
            }
        }
        (remaining, merged)
    }

    fn evaluate_conflict(
        &self,
        workspace: &mut mneme_store::Workspace,
        reads: &mneme_doc::DocumentReads,
        conflict: &mneme_notes::vault::sync::Conflict,
    ) -> Result<EvaluatedConflict, crate::model::UiError> {
        let original = self.conflict_note(reads, &conflict.original)?;
        let current = review_text(
            reads.source_bytes(original.record.record_id)?,
            &conflict.original,
        )?;
        let current_digest = digest(current.as_bytes());
        let note = ReviewedNote::of(reads, &original, current_digest);
        let other = review_text(working_bytes(&self.root, &conflict.copy)?, &conflict.copy)?;
        let copy_digest = digest(other.as_bytes());

        let ancestor = merge::find_shared_ancestor(workspace, &self.scope, reads, &original)?;
        let (three_way, merge_fallback) = match ancestor {
            merge::AncestorLookup::NoPriorRevision => {
                (None, Some(merge::MergeFallback::NoPriorAncestor))
            }
            merge::AncestorLookup::ForgottenOrErased => {
                (None, Some(merge::MergeFallback::AncestorForgottenOrErased))
            }
            merge::AncestorLookup::Found(ancestor) => {
                if ancestor.text == current || ancestor.text == other {
                    (
                        None,
                        Some(merge::MergeFallback::NotConcurrent(
                            "only one side diverged from the shared ancestor".to_owned(),
                        )),
                    )
                } else {
                    let input = mneme_notes::vault::sync::merge::Input {
                        base: &ancestor.text,
                        ours: &current,
                        theirs: &other,
                        limits: mneme_notes::vault::sync::merge::Limits::DEFAULT,
                    };
                    match mneme_notes::vault::sync::merge::three_way(input) {
                        mneme_notes::vault::sync::merge::Outcome::Clean {
                            merged,
                            hunks_applied,
                        } => {
                            if merged.len() > mneme_notes::vault::INDEX_SOURCE_LIMIT {
                                (
                                    None,
                                    Some(merge::MergeFallback::MergeRefused(
                                        "merged note exceeds the source bound".to_owned(),
                                    )),
                                )
                            } else if let Err(reason) = self.require_note_draft_free(
                                original.record.record_id,
                                &conflict.original,
                            ) {
                                (
                                    None,
                                    Some(merge::MergeFallback::NotConcurrent(reason.to_string())),
                                )
                            } else {
                                let auto_merged = self.commit_auto_merge(
                                    workspace,
                                    AutoMergeCommit {
                                        base_revision: reads.snapshot().revision,
                                        original: &original,
                                        conflict,
                                        current_digest,
                                        copy_digest,
                                        ancestor_revision: ancestor.revision,
                                        merged: &merged,
                                        hunks_applied,
                                    },
                                )?;
                                return Ok(EvaluatedConflict::AutoMerged(auto_merged));
                            }
                        }
                        mneme_notes::vault::sync::merge::Outcome::Conflict {
                            merged_preview,
                            conflicts: raw_hunks,
                        } => {
                            let hunks = merge::into_hunk_conflicts(
                                &ancestor.text,
                                &merged_preview,
                                raw_hunks,
                            );
                            (
                                Some(merge::ThreeWayConflict {
                                    ancestor_revision: ancestor.revision,
                                    ancestor_digest: ancestor.digest,
                                    merged_preview,
                                    hunks,
                                }),
                                None,
                            )
                        }
                        mneme_notes::vault::sync::merge::Outcome::Refused(refusal) => (
                            None,
                            Some(merge::MergeFallback::MergeRefused(merge::describe_refusal(
                                refusal,
                            ))),
                        ),
                    }
                }
            }
        };

        let review = ConflictReview {
            conflict: conflict.clone(),
            note,
            copy_digest,
            three_way: three_way.clone(),
        };
        Ok(EvaluatedConflict::NeedsReview(Box::new(Conflicted {
            conflict: conflict.clone(),
            comparison: Ok(mneme_notes::vault::sync::compare(&current, &other)),
            three_way,
            merge_fallback,
            review: Some(review),
        })))
    }

    fn commit_auto_merge(
        &self,
        workspace: &mut mneme_store::Workspace,
        commit: AutoMergeCommit<'_>,
    ) -> Result<merge::AutoMerged, crate::model::UiError> {
        let AutoMergeCommit {
            base_revision,
            original,
            conflict,
            current_digest,
            copy_digest,
            ancestor_revision,
            merged,
            hunks_applied,
        } = commit;
        check_working_digest(&self.root, &conflict.original, current_digest)?;
        let mut detached =
            mneme_store::payload::quarantine_working_file(&self.root, &conflict.copy)?;
        detached.keep();
        let entry = detached
            .entry()
            .ok_or_else(|| stale_review(&conflict.copy))?;
        let verify_copy = match entry.read() {
            Ok(mneme_store::payload::WorkingEntry::Regular(bytes))
                if digest(&bytes) == copy_digest =>
            {
                Ok(())
            }
            Ok(
                mneme_store::payload::WorkingEntry::Regular(_)
                | mneme_store::payload::WorkingEntry::Absent
                | mneme_store::payload::WorkingEntry::NotRegular,
            ) => Err(stale_review(&conflict.copy)),
            Err(error) => Err(error.into()),
        };
        if let Err(error) = verify_copy {
            return Err(restore_copy(entry, error));
        }
        let merged_bytes = merged.as_bytes();
        let merged_digest = digest(merged_bytes);
        let save_result = mneme_doc::Documents::new(workspace).save_source(
            mneme_doc::ImportRequest {
                actor: self.actor.clone(),
                scope: self.scope.clone(),
                base_revision,
                idempotency_key: format!(
                    "ui-threeway-{base_revision}-{}-{merged_digest}",
                    original.record.record_id
                ),
                document_id: Some(original.record.record_id),
                path: conflict.original.clone(),
                title: Some(original.title.clone()),
                policy: super::import_policy(),
                render_config: super::import_render_config(),
            },
            merged_bytes,
        );
        let saved = match save_result {
            Ok(saved) => saved,
            Err(error) => return Err(restore_copy(entry, error.into())),
        };
        if !saved.publications.iter().any(|outcome| {
            outcome.path == conflict.original
                && outcome.state == mneme_store::PublicationState::Published
        }) {
            return Err(restore_copy(
                entry,
                crate::model::UiError::Conflict(
                    "three-way merge was committed but not published; the conflict copy was kept"
                        .to_owned(),
                ),
            ));
        }
        entry.remove()?;
        Ok(merge::AutoMerged {
            path: conflict.original.clone(),
            copy: conflict.copy.clone(),
            document: saved.document_id,
            ancestor_revision,
            merged_revision: saved.workspace_revision,
            hunks_applied,
            provenance: merge::THREE_WAY_PROVENANCE,
        })
    }

    /// Settle structured three-way conflict hunks by applying `choices` over
    /// the reviewed three-way merge preview and committing the result atomically.
    pub fn settle_three_way_hunks(
        &self,
        review: &ConflictReview,
        choices: &[merge::HunkChoice],
    ) -> Result<String, crate::model::UiError> {
        let three_way = review.three_way().ok_or_else(|| {
            crate::model::UiError::State(
                "this conflict does not have a structured three-way merge preview".to_owned(),
            )
        })?;
        let merged = three_way
            .resolve_hunks(choices)
            .map_err(crate::model::UiError::State)?;
        if merged.len() > mneme_notes::vault::INDEX_SOURCE_LIMIT {
            return Err(crate::model::UiError::State(format!(
                "merged text for {} exceeds the source bound",
                review.conflict.original
            )));
        }
        self.settle_conflict(review, Resolution::UseMerged(merged))
    }

    fn conflict_note(
        &self,
        reads: &mneme_doc::DocumentReads,
        path: &str,
    ) -> Result<mneme_doc::DocumentView, crate::model::UiError> {
        let note = reads
            .document_by_path(path)
            .filter(|note| note.record.scope == self.scope)
            .ok_or_else(|| stale_review(path))?;
        if !reads
            .snapshot()
            .records
            .iter()
            .any(|record| record.record_id == note.source.source && record.scope == self.scope)
        {
            return Err(crate::model::UiError::Denied);
        }
        Ok(note)
    }

    /// Settle exactly the versions the caller compared, never a later copy at
    /// the same path. Neither side may have changed or gained a draft.
    pub fn settle_conflict(
        &self,
        review: &ConflictReview,
        resolution: Resolution,
    ) -> Result<String, crate::model::UiError> {
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        self.settle_conflict_in(&mut workspace, review, resolution)
    }

    fn settle_conflict_in(
        &self,
        workspace: &mut mneme_store::Workspace,
        review: &ConflictReview,
        resolution: Resolution,
    ) -> Result<String, crate::model::UiError> {
        let conflict = &review.conflict;
        let (original, base) =
            self.check_reviewed_note(workspace, &conflict.original, review.note)?;
        self.require_conflict_draft_free(review)?;
        let copy = self.read_reviewed_copy(review)?;
        let expected_note = match &resolution {
            Resolution::UseOther => {
                self.save_reviewed_copy(workspace, review, base, original, &copy)?
            }
            Resolution::UseMerged(merged) => {
                if merged.len() > mneme_notes::vault::INDEX_SOURCE_LIMIT {
                    return Err(crate::model::UiError::State(format!(
                        "merged text for {} exceeds the source bound",
                        conflict.original
                    )));
                }
                self.save_reviewed_copy(workspace, review, base, original, merged.as_bytes())?
            }
            Resolution::KeepCurrent | Resolution::KeepBoth => review.note,
        };
        let result = self.consume_reviewed_copy(workspace, review, expected_note, &resolution);
        Self::conflict_cleanup_result(&resolution, result)
    }

    fn conflict_cleanup_result(
        resolution: &Resolution,
        result: Result<String, crate::model::UiError>,
    ) -> Result<String, crate::model::UiError> {
        match resolution {
            Resolution::UseOther | Resolution::UseMerged(_) => result.map_err(|error| {
                crate::model::UiError::Conflict(format!(
                    "the reviewed version was saved; conflict cleanup needs attention: {error}"
                ))
            }),
            Resolution::KeepCurrent | Resolution::KeepBoth => result,
        }
    }

    fn require_conflict_draft_free(
        &self,
        review: &ConflictReview,
    ) -> Result<(), crate::model::UiError> {
        self.require_note_draft_free(review.note.document, &review.conflict.original)
    }

    fn require_note_draft_free(
        &self,
        document: mneme_core::RecordId,
        path: &str,
    ) -> Result<(), crate::model::UiError> {
        let inventory =
            crate::model::views::persistence::DraftStore::new(&self.root).discover(document);
        if !inventory.complete || !inventory.candidates.is_empty() {
            return Err(crate::model::UiError::State(format!(
                "could not establish that {path} has no unsaved changes; save or discard drafts first"
            )));
        }
        Ok(())
    }

    fn read_reviewed_copy(
        &self,
        review: &ConflictReview,
    ) -> Result<Vec<u8>, crate::model::UiError> {
        let path = &review.conflict.copy;
        let copy = working_bytes(&self.root, path)?;
        if digest(&copy) != review.copy_digest {
            return Err(stale_review(path));
        }
        Ok(copy)
    }

    fn check_reviewed_note(
        &self,
        workspace: &mut mneme_store::Workspace,
        path: &str,
        expected: ReviewedNote,
    ) -> Result<(mneme_doc::DocumentView, mneme_core::WorkspaceRevisionId), crate::model::UiError>
    {
        let reads = mneme_doc::Documents::new(workspace).current_reads()?;
        let note = self.conflict_note(&reads, path)?;
        if ReviewedNote::of(&reads, &note, expected.digest) != expected {
            return Err(stale_review(path));
        }
        check_working_digest(&self.root, path, expected.digest)?;
        Ok((note, reads.snapshot().revision))
    }

    fn save_reviewed_copy(
        &self,
        workspace: &mut mneme_store::Workspace,
        review: &ConflictReview,
        base_revision: mneme_core::WorkspaceRevisionId,
        original: mneme_doc::DocumentView,
        bytes: &[u8],
    ) -> Result<ReviewedNote, crate::model::UiError> {
        let content_digest = digest(bytes);
        let saved = mneme_doc::Documents::new(workspace).save_source(
            mneme_doc::ImportRequest {
                actor: self.actor.clone(),
                scope: self.scope.clone(),
                base_revision,
                idempotency_key: format!(
                    "ui-settle-{base_revision}-{}-{content_digest}",
                    review.note.document
                ),
                document_id: Some(review.note.document),
                path: review.conflict.original.clone(),
                title: Some(original.title),
                policy: super::import_policy(),
                render_config: super::import_render_config(),
            },
            bytes,
        )?;
        if !saved.publications.iter().any(|outcome| {
            outcome.path == review.conflict.original
                && outcome.state == mneme_store::PublicationState::Published
        }) {
            return Err(crate::model::UiError::Conflict(
                "the reviewed text was committed but not published; the conflict copy was kept"
                    .to_owned(),
            ));
        }
        Ok(ReviewedNote {
            document: saved.document_id,
            revision: saved.document_revision,
            source: saved.source,
            digest: saved.source_digest,
            generation: review.note.generation,
        })
    }

    fn consume_reviewed_copy(
        &self,
        workspace: &mut mneme_store::Workspace,
        review: &ConflictReview,
        expected_note: ReviewedNote,
        resolution: &Resolution,
    ) -> Result<String, crate::model::UiError> {
        let conflict = &review.conflict;
        // Move the directory entry before the last comparison. A writer can
        // create a new file at the old path, but we never unlink that path.
        let mut detached =
            mneme_store::payload::quarantine_working_file(&self.root, &conflict.copy)?;
        // Explicit recovery below never overwrites a copy that appeared at the
        // original path, even on a filesystem without hard links.
        detached.keep();
        let entry = detached
            .entry()
            .ok_or_else(|| stale_review(&conflict.copy))?;
        let result = self
            .check_reviewed_note(workspace, &conflict.original, expected_note)
            .and_then(|_| self.finish_resolution(review, resolution, entry));
        match result {
            Ok(message) => Ok(message),
            Err(error) => Err(restore_copy(entry, error)),
        }
    }

    fn finish_resolution(
        &self,
        review: &ConflictReview,
        resolution: &Resolution,
        entry: &mneme_store::payload::QuarantinedFile,
    ) -> Result<String, crate::model::UiError> {
        let conflict = &review.conflict;
        match entry.read()? {
            mneme_store::payload::WorkingEntry::Regular(bytes)
                if digest(&bytes) == review.copy_digest => {}
            mneme_store::payload::WorkingEntry::Regular(_)
            | mneme_store::payload::WorkingEntry::Absent
            | mneme_store::payload::WorkingEntry::NotRegular => {
                return Err(stale_review(&conflict.copy));
            }
        }
        match resolution {
            Resolution::KeepCurrent => {
                entry.remove()?;
                Ok(format!(
                    "kept {}; the other version was deleted",
                    conflict.original
                ))
            }
            Resolution::UseOther => {
                entry.remove()?;
                Ok(format!("{} now holds the other version", conflict.original))
            }
            Resolution::UseMerged(_) => {
                entry.remove()?;
                Ok(format!(
                    "{} now holds the three-way merged version",
                    conflict.original
                ))
            }
            Resolution::KeepBoth => keep_both(&self.root, entry, &conflict.original),
        }
    }

    /// Add the workspace directory to the folder's `.gitignore` and
    /// `.stignore`, so git and Syncthing leave each device's workspace alone.
    /// Returns the files that changed; other lines are kept.
    pub fn ignore_workspace(&self) -> Result<Vec<String>, crate::model::UiError> {
        let folder = self.folder().ok_or_else(|| {
            crate::model::UiError::State(
                "this vault does not keep its notes in a folder".to_owned(),
            )
        })?;
        let (written, warnings) = protection::install(&folder);
        if !warnings.is_empty() {
            return Err(crate::model::UiError::Io(warnings.join(" · ")));
        }
        Ok(written)
    }
}

impl ReviewedNote {
    fn of(
        reads: &mneme_doc::DocumentReads,
        note: &mneme_doc::DocumentView,
        digest: mneme_core::ContentDigest,
    ) -> ReviewedNote {
        ReviewedNote {
            document: note.record.record_id,
            revision: note.record.revision_id,
            source: note.source,
            digest,
            generation: reads.snapshot().eligibility_generation,
        }
    }
}

fn digest(bytes: &[u8]) -> mneme_core::ContentDigest {
    mneme_core::ContentDigest::of_source_bytes(bytes)
}

fn stale_review(path: &str) -> crate::model::UiError {
    crate::model::UiError::Conflict(format!(
        "{path} changed since the comparison; review both versions again"
    ))
}

fn missing_changed(path: &str) -> crate::model::UiError {
    crate::model::UiError::Conflict(format!(
        "{path} or its note changed after the missing-file check; check the Inbox again"
    ))
}

fn working_bytes(root: &std::path::Path, path: &str) -> Result<Vec<u8>, crate::model::UiError> {
    match mneme_store::payload::inspect_working_file(root, path)? {
        mneme_store::payload::WorkingEntry::Regular(bytes) => Ok(bytes),
        mneme_store::payload::WorkingEntry::Absent
        | mneme_store::payload::WorkingEntry::NotRegular => Err(stale_review(path)),
    }
}

fn check_working_digest(
    root: &std::path::Path,
    path: &str,
    expected: mneme_core::ContentDigest,
) -> Result<(), crate::model::UiError> {
    if digest(&working_bytes(root, path)?) != expected {
        return Err(stale_review(path));
    }
    Ok(())
}

fn restore_copy(
    entry: &mneme_store::payload::QuarantinedFile,
    reason: crate::model::UiError,
) -> crate::model::UiError {
    match rename_no_replace(entry.path(), entry.target()) {
        Ok(()) => reason,
        Err(error) => crate::model::UiError::Conflict(format!(
            "{reason}; could not restore the copy without overwriting a path ({error}); check {}",
            entry.path().display()
        )),
    }
}

fn keep_both(
    root: &std::path::Path,
    entry: &mneme_store::payload::QuarantinedFile,
    original: &str,
) -> Result<String, crate::model::UiError> {
    let working = mneme_store::payload::working_directory(root)?;
    for attempt in 1..=KEPT_NAME_ATTEMPTS {
        let kept = mneme_notes::vault::sync::kept_name(original, attempt);
        let target = working.join(mneme_store::payload::validate_relative_path(&kept)?);
        match rename_no_replace(entry.path(), &target) {
            Ok(()) => return Ok(format!("kept both: the other version is now {kept}")),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(io_error(&error)),
        }
    }
    Err(crate::model::UiError::State(format!(
        "no free name is left beside {original}"
    )))
}

/// Rename without ever replacing an entry created by the sync tool.
fn rename_no_replace(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        from,
        rustix::fs::CWD,
        to,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(std::io::Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDITED_COPY: &str = "# Beds\nNew work saved during publication.\n";
    const REVIEWED_COPY: &str = "# Beds\nReviewed other version.\n";

    struct UpdateDuringSave(std::path::PathBuf);

    impl mneme_store::FaultInjector for UpdateDuringSave {
        fn inject(&self, point: mneme_store::FaultPoint) -> bool {
            if point == mneme_store::FaultPoint::AfterFileReplace {
                std::fs::write(&self.0, EDITED_COPY).expect("external edit during publication");
            }
            false
        }
    }

    #[test]
    fn a_copy_edited_during_publication_stays_after_the_reviewed_text_commits() {
        let temp = tempfile::tempdir().expect("folder");
        let original = temp.path().join("Beds.md");
        let copy = temp
            .path()
            .join("Beds.sync-conflict-20260501-101010-ABCDEFG.md");
        std::fs::write(&original, "# Beds\nCurrent version.\n").expect("original");
        std::fs::write(&copy, REVIEWED_COPY).expect("copy");
        let scope =
            mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "garden").expect("scope");
        let vault =
            super::super::Vault::ensure_folder(temp.path(), "ui-test", scope).expect("vault");
        let report = vault.sync_folder(&super::Scan::empty()).expect("scan");
        let review = report.conflicts[0].review().expect("reviewed copy");
        let config = mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(UpdateDuringSave(copy.clone())),
        );
        let mut workspace = mneme_store::Workspace::open(vault.root(), config).expect("workspace");
        let error = vault
            .settle_conflict_in(&mut workspace, review, super::Resolution::UseOther)
            .expect_err("the newer copy cannot be consumed");
        assert!(error.to_string().contains("reviewed version was saved"));
        assert_eq!(
            std::fs::read_to_string(&copy).expect("edited copy is still at its path"),
            EDITED_COPY
        );
        assert_eq!(
            std::fs::read_to_string(&original).expect("published note"),
            REVIEWED_COPY
        );
        let index = vault.index().expect("index");
        assert_eq!(index.source(review.note.document), Some(REVIEWED_COPY));
    }

    #[test]
    fn an_unchanged_file_keeps_its_digest_and_a_changed_one_is_read_again() {
        let temp = tempfile::tempdir().expect("temp");
        let folder = temp.path();
        std::fs::create_dir_all(folder.join("deep/.hidden")).expect("dirs");
        std::fs::write(folder.join("a.md"), b"# A\n").expect("a");
        std::fs::write(folder.join("deep/b.adoc"), b"= B\n").expect("b");
        std::fs::write(folder.join("deep/.hidden/c.md"), b"# C\n").expect("hidden");
        std::fs::write(folder.join("image.png"), b"png").expect("image");
        let workspace = mneme_store::Workspace::create_for_folder(
            folder,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("workspace");
        let root = workspace.root().to_path_buf();
        let first = walk(&root, &Scan::empty()).expect("walk");
        let paths: Vec<String> = first.found().into_iter().map(|file| file.path).collect();
        assert_eq!(paths, vec!["a.md".to_owned(), "deep/b.adoc".to_owned()]);
        // A stale entry with the same size and time keeps its recorded digest,
        // which proves the file was not read again.
        let mut remembered = first.clone();
        let stale = mneme_core::ContentDigest::of_source_bytes(b"remembered");
        if let Some(scanned) = remembered.files.get_mut("a.md") {
            scanned.digest = stale;
        }
        let again = walk(&root, &remembered).expect("walk again");
        assert_eq!(again.files.get("a.md").map(|file| file.digest), Some(stale));
        std::fs::write(folder.join("a.md"), b"# A, longer\n").expect("edit");
        let edited = walk(&root, &remembered).expect("walk edited");
        assert_eq!(
            edited.files.get("a.md").map(|file| file.digest),
            Some(mneme_core::ContentDigest::of_source_bytes(b"# A, longer\n"))
        );
    }
}

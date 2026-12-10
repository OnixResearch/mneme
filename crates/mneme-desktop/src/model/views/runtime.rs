//! Document state, reader handles, and shell-facing labels.

/// The current canonical document and its projection identity.
#[derive(Clone, Debug)]
pub struct DocumentState {
    pub document: mneme_core::RecordId,
    pub path: String,
    pub title: String,
    pub entity: Option<mneme_core::RecordId>,
    pub source: String,
    /// The exact source revision the document renders, as the engine names
    /// it: the identity to look the note up by, never its display path.
    pub source_pin: mneme_doc::SourcePin,
    pub revision: mneme_core::WorkspaceRevisionId,
    pub generation: u64,
    pub scope: mneme_core::ScopeId,
    pub schema_version: u32,
    pub rule_version: String,
    pub index_version: String,
    /// Current panel cache. It is populated only for the metadata above.
    pub cached_rows: Vec<super::entities::ProjectedEntity>,
    /// Bounded, plain-text source snippets for the shared view cache.
    pub cached_snippets: Vec<String>,
    /// Set when current access or erasure policy prevents redisplay.
    pub unavailable: Option<String>,
    pub draft: Option<super::persistence::Draft>,
    pub diagnostics: Vec<String>,
    pub status: String,
    pub publication: String,
    /// Startup recovery failure, when the workspace could not be recovered.
    ///
    /// Recovery runs whenever the controller opens a workspace. A failure is
    /// reported here and never aborts read-only startup.
    pub recovery: Option<String>,
}

impl DocumentState {
    /// Whether the recoverable draft is based on an earlier revision.
    ///
    /// A draft in this state can only be committed after a rebase, so the shell
    /// offers rebase, discard, and save-as-conflict-copy instead of a save that
    /// would fail.
    pub fn draft_base_is_behind(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|draft| draft.base_revision != self.revision)
    }
}

/// Result of a UI save or property edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiOutcome {
    pub revision: mneme_core::WorkspaceRevisionId,
    pub generation: u64,
    pub status: String,
    pub publication: String,
}

/// A typed interaction translated by the application adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum UiIntent {
    SaveDraft,
    /// Drop the recoverable draft and keep the committed source.
    DiscardDraft,
    /// Move the draft's base onto the current committed revision.
    RebaseDraft,
    Refresh,
    EditProperty {
        selection: super::entities::Selection,
        name: String,
        value: mneme_core::Value,
    },
    ChangeBinding {
        selection: super::entities::Selection,
        entity: Option<mneme_core::RecordId>,
    },
}

/// A cloneable, read-only view over one workspace root and authorized scope.
///
/// A reader holds no mutable state. Every read opens a short-lived handle whose
/// verified-record facts come from one shared cache, so the shell can move a
/// panel read into a background task while the controller stays on the UI
/// thread (DesktopAudit-10).
#[derive(Clone)]
pub struct ViewReader {
    pub(crate) root: std::path::PathBuf,
    pub(crate) scope: mneme_core::ScopeId,
    pub(crate) clock: std::sync::Arc<dyn mneme_store::Clock>,
    pub(crate) faults: std::sync::Arc<dyn mneme_store::FaultInjector>,
    pub(crate) cache: mneme_store::SharedRecordCache,
}

impl std::fmt::Debug for ViewReader {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ViewReader")
            .field("root", &self.root)
            .field("scope", &self.scope)
            .finish_non_exhaustive()
    }
}

impl ViewReader {
    /// Read views over `root` for `scope` with the process-default clock and
    /// fault injector.
    pub fn open(
        root: impl AsRef<std::path::Path>,
        scope: mneme_core::ScopeId,
        cache: mneme_store::SharedRecordCache,
    ) -> Self {
        ViewReader {
            root: root.as_ref().to_path_buf(),
            scope,
            clock: std::sync::Arc::new(mneme_store::SystemClock),
            faults: std::sync::Arc::new(mneme_store::NoFaults),
            cache,
        }
    }

    /// Read one bounded table page from the current authorized snapshot.
    pub fn table(
        &self,
        query: &super::tables::TableQuery,
    ) -> Result<super::tables::TablePage, super::super::UiError> {
        let workspace = self.workspace_handle()?;
        super::tables::build_table_page(&workspace, &self.scope, query)
    }

    /// Read one bounded entity graph from the current authorized snapshot.
    pub fn graph(
        &self,
        query: &super::relations::GraphQuery,
    ) -> Result<super::relations::GraphPage, super::super::UiError> {
        let workspace = self.workspace_handle()?;
        super::relations::build_graph_page(&workspace, &self.scope, query)
    }

    /// List checkpoint records available in the current authorized snapshot.
    pub fn checkpoints(
        &self,
    ) -> Result<Vec<super::audit::CheckpointSummary>, super::super::UiError> {
        let workspace = self.workspace_handle()?;
        let handle = workspace.current_snapshot_handle()?;
        let mut budget = mneme_store::ScanBudget::new(1_000_000);
        let records = handle.by_kind(mneme_core::RecordKind::Checkpoint, &mut budget)?;
        let mut checkpoints = records
            .iter()
            .filter(|record| record.scope == self.scope)
            .map(checkpoint_summary)
            .collect::<Vec<_>>();
        checkpoints.sort_by_key(|checkpoint| checkpoint.checkpoint.to_hex());
        Ok(checkpoints)
    }

    /// Build a read-only checkpoint/resume context. This method never executes
    /// a planned or attempted external action.
    #[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
    pub fn checkpoint_inspector(
        &self,
        checkpoint: mneme_core::RecordId,
    ) -> Result<super::audit::CheckpointInspection, super::super::UiError> {
        let mut workspace = self.workspace_handle()?;
        let metadata = super::ViewMetadata::capture(&workspace, &self.scope)?;
        let memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
        let view = memory.view()?;
        let record = view.record(checkpoint)?;
        if record.kind != mneme_core::RecordKind::Checkpoint {
            return Err(super::super::UiError::Denied);
        }
        if record.scope != self.scope {
            return Err(super::super::UiError::Denied);
        }
        inspect_scoped_checkpoint(&view, record, metadata)
    }

    /// Open one handle on this reader's workspace.
    pub(crate) fn workspace_handle(&self) -> Result<mneme_store::Workspace, super::super::UiError> {
        super::super::open_workspace_with(&self.root, &self.clock, &self.faults, &self.cache)
    }

    /// Open one strictly read-only handle on this reader's workspace.
    pub(crate) fn read_only_handle(&self) -> Result<mneme_store::Workspace, super::super::UiError> {
        super::super::open_read_only_workspace_with(
            &self.root,
            &self.clock,
            &self.faults,
            &self.cache,
        )
    }
}

fn checkpoint_summary(record: &mneme_core::RecordEnvelope) -> super::audit::CheckpointSummary {
    super::audit::CheckpointSummary {
        checkpoint: record.record_id,
        goal: super::audit::checkpoint_goal(record),
        state: super::audit::checkpoint_state(record),
    }
}

fn inspect_scoped_checkpoint(
    view: &mneme_memory::View,
    record: &mneme_core::RecordEnvelope,
    metadata: super::ViewMetadata,
) -> Result<super::audit::CheckpointInspection, super::super::UiError> {
    let (checkpoint_revision, ids, verified) = view.checkpoint_revision(record.record_id)?;
    let verified = verified
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
    let groups = super::audit::checkpoint_episode_groups(view, ids, &verified, &metadata.scope)?;
    Ok(assemble_checkpoint(
        record,
        metadata,
        (checkpoint_revision, view.revision()),
        groups,
        verified,
    ))
}

fn assemble_checkpoint(
    record: &mneme_core::RecordEnvelope,
    metadata: super::ViewMetadata,
    (checkpoint_revision, current_revision): (
        mneme_core::WorkspaceRevisionId,
        mneme_core::WorkspaceRevisionId,
    ),
    episodes: super::audit::CheckpointEpisodeGroups,
    verified: std::collections::BTreeSet<mneme_core::RecordId>,
) -> super::audit::CheckpointInspection {
    super::audit::CheckpointInspection {
        metadata,
        checkpoint: record.record_id,
        goal: super::audit::checkpoint_goal(record),
        state: super::audit::checkpoint_state(record),
        note: super::audit::checkpoint_note(record),
        checkpoint_revision,
        current_revision,
        revision_changed: checkpoint_revision != current_revision,
        planned: episodes.planned,
        attempts: episodes.attempts,
        observations: episodes.observations,
        outcomes: episodes.outcomes,
        other: episodes.other,
        verified_outcomes: verified.into_iter().collect(),
        unresolved_attempts: episodes.unresolved_attempts,
    }
}

impl DocumentState {
    pub(crate) fn refresh_diagnostics(&mut self) {
        self.diagnostics = super::super::diagnostics(
            self.draft
                .as_ref()
                .map_or(&self.source, |draft| &draft.source),
        );
    }
}

/// Whole milliseconds since `started`, saturating rather than wrapping.
#[allow(unknown_lints, ambient_clock)] // live capture times itself on the wall clock
pub fn elapsed_ms(started: std::time::Instant) -> u64 {
    let elapsed = started.elapsed();
    elapsed
        .as_secs()
        .saturating_mul(1000)
        .saturating_add(u64::from(elapsed.subsec_millis()))
}

/// Compose a preview label without invoking HTML or a network fetch.
pub fn preview_label(state: &DocumentState) -> String {
    if let Some(reason) = &state.unavailable {
        return format!(
            "UNAVAILABLE · document {} · revision {} · generation {} · scope {} · schema {} · rules {} · index {}\n\n{reason}",
            state.document,
            state.revision,
            state.generation,
            state.scope,
            state.schema_version,
            state.rule_version,
            state.index_version
        );
    }
    let source = state
        .draft
        .as_ref()
        .map_or(state.source.as_str(), |draft| draft.source.as_str());
    let status = if state.draft.is_some() {
        "DRAFT"
    } else {
        "COMMITTED"
    };
    format!(
        "{status} · {} · revision {} · generation {} · scope {} · schema {} · rules {} · index {}\n\n{}",
        state.path,
        state.revision,
        state.generation,
        state.scope,
        state.schema_version,
        state.rule_version,
        state.index_version,
        source
    )
}

/// Render a property value using typed Preserves text, never coerced JSON.
pub fn property_text(value: &mneme_core::Value) -> String {
    mneme_core::text::render(value)
}

/// A label for a selection's identity domain.
pub fn selection_label(selection: &super::entities::Selection) -> String {
    format!(
        "component {} → entity {} at {}",
        selection.projection.0, selection.canonical, selection.revision
    )
}

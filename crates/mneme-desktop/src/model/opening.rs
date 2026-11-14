//! How a controller opens its workspace: the clock, fault injector and record
//! cache its handles share, and which recovery the open runs.

/// Which workspace recovery opening a controller runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OpenRecovery {
    /// Startup recovery: sweep orphaned staging files, verify the current
    /// manifest from disk and resume pending publication intents.
    Startup,
    /// Startup recovery already ran for this workspace in this process, so only
    /// pending publication intents resume. The sweep and the from-disk
    /// verification read every retained payload, which a note switch in a
    /// large vault cannot afford.
    Publications,
}

/// Everything opening a controller needs besides the document.
pub(crate) struct ControllerOpen {
    pub(super) root: std::path::PathBuf,
    pub(super) actor: String,
    pub(super) scope: mneme_core::ScopeId,
    pub(super) document: mneme_core::RecordId,
    pub(super) clock: std::sync::Arc<dyn mneme_store::Clock>,
    pub(super) faults: std::sync::Arc<dyn mneme_store::FaultInjector>,
    pub(super) cache: mneme_store::SharedRecordCache,
    pub(crate) recovery: OpenRecovery,
}

impl ControllerOpen {
    /// Process-default clock and fault injector with an explicit cache.
    pub(crate) fn with_defaults(
        root: impl AsRef<std::path::Path>,
        actor: impl Into<String>,
        scope: mneme_core::ScopeId,
        document: mneme_core::RecordId,
        cache: mneme_store::SharedRecordCache,
    ) -> Self {
        ControllerOpen {
            root: root.as_ref().to_path_buf(),
            actor: actor.into(),
            scope,
            document,
            clock: std::sync::Arc::new(mneme_store::SystemClock),
            faults: std::sync::Arc::new(mneme_store::NoFaults),
            cache,
            recovery: OpenRecovery::Startup,
        }
    }

    /// An explicit workspace configuration with a fresh cache.
    pub(super) fn from_config(
        root: impl AsRef<std::path::Path>,
        actor: impl Into<String>,
        scope: mneme_core::ScopeId,
        document: mneme_core::RecordId,
        config: mneme_store::WorkspaceConfig,
    ) -> Self {
        ControllerOpen {
            root: root.as_ref().to_path_buf(),
            actor: actor.into(),
            scope,
            document,
            clock: std::sync::Arc::from(config.clock),
            faults: std::sync::Arc::from(config.faults),
            cache: mneme_store::SharedRecordCache::new(),
            recovery: OpenRecovery::Startup,
        }
    }
}

/// Run the recovery `mode` names and report a failure without aborting.
pub(crate) fn recover_workspace(
    workspace: &mut mneme_store::Workspace,
    mode: OpenRecovery,
) -> Option<String> {
    match mode {
        OpenRecovery::Startup => workspace
            .recover()
            .err()
            .map(|error| format!("workspace recovery failed: {error}")),
        OpenRecovery::Publications => workspace
            .publish_pending()
            .err()
            .map(|error| format!("publication recovery failed: {error}")),
    }
}

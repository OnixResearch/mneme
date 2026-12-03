//! Recovery custody for the default sync directory during a first pull.

const SAVED_SYNC: &str = ".saved-sync";

pub(super) struct PullCustody {
    destination: std::path::PathBuf,
    parent: std::path::PathBuf,
    stage: std::path::PathBuf,
    // Keep the stable lock inode; an interrupted pull releases the lock, not the stage.
    lock: std::fs::File,
}

struct CustodyPaths {
    destination: std::path::PathBuf,
    parent: std::path::PathBuf,
    stage: std::path::PathBuf,
    lock_path: std::path::PathBuf,
}

impl PullCustody {
    pub(super) fn open(requested: &std::path::Path) -> Result<Option<Self>, crate::CliError> {
        let Some(paths) = custody_paths(requested)? else {
            return Ok(None);
        };
        let lock =
            open_lock(&paths.lock_path).map_err(|error| prepare_problem(requested, error))?;
        acquire_lock(&lock, &paths.destination)?;
        let staging = Self {
            destination: paths.destination,
            stage: paths.stage,
            parent: paths.parent,
            lock,
        };
        // Repair interrupted pulls before reading (or generating) any local identity.
        staging.restore()?;
        Ok(Some(staging))
    }

    fn prepare(&self) -> Result<Option<std::path::PathBuf>, crate::CliError> {
        self.prepare_inner().map_err(|error| self.problem(&error))
    }

    fn prepare_inner(&self) -> std::io::Result<Option<std::path::PathBuf>> {
        if !is_stageable(&self.destination)? {
            return Ok(None);
        }
        create_recovery_directory(&self.stage)?;
        if let Err(error) = self.move_to_stage() {
            return match self.restore_inner() {
                Ok(()) => Err(error),
                Err(restore_error) => Err(std::io::Error::other(format!(
                    "{error}; restore failed: {restore_error}"
                ))),
            };
        }
        Ok(Some(self.stage.join(SAVED_SYNC)))
    }

    fn move_to_stage(&self) -> std::io::Result<()> {
        sync_dir(&self.parent)?;
        if inspect(&self.destination)?.is_some() {
            // Refuse a destination that changed since prepare_inner's scan.
            require_directory(&std::fs::symlink_metadata(&self.destination)?)?;
            let source = self.destination.join("sync");
            if let Some(metadata) = inspect(&source)? {
                require_directory(&metadata)?;
                rename_noreplace(&source, &self.stage.join(SAVED_SYNC))?;
                sync_dir(&self.stage)?;
                sync_dir(&self.destination)?;
            }
            std::fs::remove_dir(&self.destination)?;
            sync_dir(&self.parent)?;
        }
        Ok(())
    }

    fn restore_after<T>(&self, result: Result<T, crate::CliError>) -> Result<T, crate::CliError> {
        match (result, self.restore()) {
            (Ok(value), Ok(())) => Ok(value),
            (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
            (Err(pull_error), Err(restore_error)) => Err(crate::CliError::Message(format!(
                "{pull_error}; {restore_error}"
            ))),
        }
    }

    fn restore(&self) -> Result<(), crate::CliError> {
        self.restore_inner().map_err(|error| self.problem(&error))
    }

    fn restore_inner(&self) -> std::io::Result<()> {
        let Some(metadata) = inspect(&self.stage)? else {
            return Ok(());
        };
        require_directory(&metadata)?;
        require_saved_only(&self.stage)?;
        let saved_sync = self.stage.join(SAVED_SYNC);
        if let Some(metadata) = inspect(&saved_sync)? {
            require_directory(&metadata)?;
            self.restore_saved_directory(&saved_sync)?;
        }
        // Never recurse, even for a stage left behind by an interrupted pull.
        std::fs::remove_dir(&self.stage)?;
        sync_dir(&self.parent)
    }

    fn restore_saved_directory(&self, saved_sync: &std::path::Path) -> std::io::Result<()> {
        match std::fs::create_dir(&self.destination) {
            Ok(()) => sync_dir(&self.parent)?,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                require_directory(&std::fs::symlink_metadata(&self.destination)?)?;
            }
            Err(error) => return Err(error),
        }
        // No check-then-rename: even an empty concurrently created sync directory wins.
        rename_noreplace(saved_sync, &self.destination.join("sync"))?;
        sync_dir(&self.destination)?;
        sync_dir(&self.stage)
    }

    fn problem(&self, error: &std::io::Error) -> crate::CliError {
        crate::CliError::Message(format!(
            "sync state staging for {}: {error}; check recovery directory {} before retrying",
            self.destination.display(),
            self.stage.display()
        ))
    }
}

fn custody_paths(requested: &std::path::Path) -> Result<Option<CustodyPaths>, crate::CliError> {
    let context = |error| prepare_problem(requested, error);
    let named = nameable_destination(requested).map_err(context)?;
    let name = named.file_name().ok_or_else(missing_directory_name)?;
    let parent = canonical_parent(&named).map_err(context)?;
    let destination = parent.join(name);
    let stage = sibling(&parent, ".mneme-sync-stage-", name);
    if !needs_custody(&destination, &stage).map_err(context)? {
        return Ok(None);
    }
    let lock_path = sibling(&parent, ".mneme-sync-pull-", name);
    Ok(Some(CustodyPaths {
        destination,
        parent,
        stage,
        lock_path,
    }))
}

/// Publish within custody when a first pull needs the destination path absent.
pub(super) fn with_custody<T>(
    custody: Option<&PullCustody>,
    state_dir: std::path::PathBuf,
    pull: impl FnOnce(std::path::PathBuf) -> Result<T, crate::CliError>,
) -> Result<T, crate::CliError> {
    if let Some(custody) = custody
        && let Some(saved_sync) = custody.prepare()?
    {
        return custody.restore_after(pull(saved_sync));
    }
    pull(state_dir)
}

impl Drop for PullCustody {
    fn drop(&mut self) {
        // With flock, a forked child can keep the open file description
        // alive after this descriptor closes, even with close-on-exec set.
        if let Err(error) = self.lock.unlock() {
            eprintln!(
                "unlock sync pull at {}: {error}",
                self.destination.display()
            );
        }
    }
}

fn nameable_destination(
    path: &std::path::Path,
) -> std::io::Result<std::borrow::Cow<'_, std::path::Path>> {
    if path.file_name().is_none() && has_ledger(path)? {
        return std::fs::canonicalize(path).map(std::borrow::Cow::Owned);
    }
    Ok(std::borrow::Cow::Borrowed(path))
}

fn canonical_parent(path: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    std::fs::create_dir_all(parent)?;
    std::fs::canonicalize(parent)
}

fn sibling(parent: &std::path::Path, prefix: &str, name: &std::ffi::OsStr) -> std::path::PathBuf {
    let mut path = parent.join(prefix).into_os_string();
    path.push(name);
    path.into()
}

fn has_ledger(destination: &std::path::Path) -> std::io::Result<bool> {
    destination.join(mneme_store::LEDGER_FILE).try_exists()
}

fn require_saved_only(stage: &std::path::Path) -> std::io::Result<()> {
    // A sibling with foreign contents is a collision, not an abandoned pull.
    for entry in std::fs::read_dir(stage)? {
        if entry?.file_name() != SAVED_SYNC {
            return Err(std::io::Error::other(
                "unexpected recovery directory contents",
            ));
        }
    }
    Ok(())
}

fn needs_custody(destination: &std::path::Path, stage: &std::path::Path) -> std::io::Result<bool> {
    // Ordinary pulls into an initialized workspace need no write access to its parent.
    // An interrupted restore still has a sibling stage that must be recovered first.
    Ok(!has_ledger(destination)? || inspect(stage)?.is_some())
}

fn open_lock(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

fn acquire_lock(
    lock: &std::fs::File,
    destination: &std::path::Path,
) -> Result<(), crate::CliError> {
    lock.try_lock().map_err(|error| {
        crate::CliError::Message(format!(
            "lock sync pull at {}: {error}",
            destination.display()
        ))
    })
}

fn missing_directory_name() -> crate::CliError {
    crate::CliError::Message("sync pull destination must have a directory name".to_owned())
}

fn prepare_problem(path: &std::path::Path, error: std::io::Error) -> crate::CliError {
    crate::CliError::Message(format!("prepare sync pull at {}: {error}", path.display()))
}

fn is_stageable(destination: &std::path::Path) -> std::io::Result<bool> {
    let Some(metadata) = inspect(destination)? else {
        return Ok(true);
    };
    // Leave initialized workspaces and nonempty non-workspaces to the engine.
    if !metadata.is_dir() || has_ledger(destination)? {
        return Ok(false);
    }
    for entry in std::fs::read_dir(destination)? {
        let entry = entry?;
        if entry.file_name() != "sync" || !entry.file_type()?.is_dir() {
            return Ok(false);
        }
    }
    Ok(true)
}

fn create_recovery_directory(path: &std::path::Path) -> std::io::Result<()> {
    // The recovery directory must never be an auto-deleting TempDir.
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

fn inspect(path: &std::path::Path) -> std::io::Result<Option<std::fs::Metadata>> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn require_directory(metadata: &std::fs::Metadata) -> std::io::Result<()> {
    if !metadata.is_dir() {
        return Err(std::io::Error::other("expected a real directory"));
    }
    Ok(())
}

#[cfg(unix)]
fn sync_dir(path: &std::path::Path) -> std::io::Result<()> {
    std::fs::File::open(path)?.sync_all()
}

#[cfg(not(unix))]
fn sync_dir(_path: &std::path::Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
fn rename_noreplace(
    source: &std::path::Path,
    destination: &std::path::Path,
) -> std::io::Result<()> {
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        source,
        rustix::fs::CWD,
        destination,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(std::io::Error::from)
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos")))]
fn rename_noreplace(
    _source: &std::path::Path,
    _destination: &std::path::Path,
) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "atomic sync state moves are not supported on this platform",
    ))
}

#[cfg(all(
    test,
    any(target_os = "linux", target_os = "android", target_os = "macos")
))]
mod tests {
    type TestOutcome<T = ()> = Result<T, Box<dyn std::error::Error>>;

    fn open_stage(destination: &std::path::Path) -> TestOutcome<super::PullCustody> {
        super::PullCustody::open(destination)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "expected sync custody for an uninitialized workspace".into())
    }

    fn prepare_stage(staging: &super::PullCustody) -> TestOutcome<std::path::PathBuf> {
        staging
            .prepare()
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "expected staged sync state".into())
    }

    #[test]
    fn failed_pull_restores_original_sync_state() -> TestOutcome {
        let root = tempfile::tempdir()?;
        let destination = root.path().join("vault");
        let sync = destination.join("sync");
        let identity = sync.join("identity.key");
        std::fs::create_dir_all(sync)?;
        std::fs::write(&identity, b"synthetic identity")?;
        let staging = open_stage(&destination)?;
        let result = super::with_custody::<()>(Some(&staging), destination.join("sync"), |path| {
            assert_eq!(path, staging.stage.join(super::SAVED_SYNC));
            assert!(!destination.exists());
            Err(crate::CliError::Message(
                "synthetic pull failure".to_owned(),
            ))
        });
        let error = result.err().ok_or("expected the pull error")?;
        assert_eq!(error.to_string(), "synthetic pull failure");
        assert_eq!(std::fs::read(identity)?, b"synthetic identity");
        assert!(!std::fs::exists(&staging.stage)?);
        Ok(())
    }

    #[test]
    fn interrupted_pull_retry_preserves_both_sides_of_sync_collision() -> TestOutcome {
        let root = tempfile::tempdir()?;
        let destination = root.path().join("vault");
        let target = destination.join("sync");
        std::fs::create_dir_all(&target)?;
        std::fs::write(target.join("state.json"), b"synthetic state")?;
        let staging = open_stage(&destination)?;
        let saved = prepare_stage(&staging)?;
        // A descriptor copy must not extend custody beyond its owner.
        let inherited_lock = staging.lock.try_clone()?;
        // Dropping without finalization models an interrupted pull. The next
        // pull must not replace even an empty sync directory at the destination.
        drop(staging);
        std::fs::create_dir_all(&target)?;
        let error = super::PullCustody::open(&destination)
            .err()
            .ok_or("expected a sync collision")?;
        assert!(
            error.to_string().contains(".mneme-sync-stage-vault"),
            "{error}"
        );
        assert!(target.is_dir());
        assert_eq!(std::fs::read(saved.join("state.json"))?, b"synthetic state");
        std::fs::remove_dir(&target)?;

        let _retry = open_stage(&destination)?;
        assert_eq!(
            std::fs::read(target.join("state.json"))?,
            b"synthetic state"
        );
        assert!(!std::fs::exists(
            saved.parent().ok_or("missing recovery directory")?
        )?);
        drop(inherited_lock);
        Ok(())
    }
}

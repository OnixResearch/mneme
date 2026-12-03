//! Recovery custody for the default sync directory during a first pull.

use std::path::{Path, PathBuf};

const SAVED_SYNC: &str = ".saved-sync";

pub(super) struct PullCustody {
    destination: PathBuf,
    parent: PathBuf,
    stage: PathBuf,
    // Keep the stable lock inode; an interrupted pull releases the lock, not the stage.
    _lock: std::fs::File,
}

impl PullCustody {
    pub(super) fn open(destination: &Path) -> Result<Option<Self>, crate::CliError> {
        let context = |error| {
            crate::CliError::Message(format!(
                "prepare sync pull at {}: {error}",
                destination.display()
            ))
        };
        let canonical;
        let destination = if destination.file_name().is_none()
            && destination
                .join(mneme_store::LEDGER_FILE)
                .try_exists()
                .map_err(context)?
        {
            canonical = std::fs::canonicalize(destination).map_err(context)?;
            canonical.as_path()
        } else {
            destination
        };
        let name = destination.file_name().ok_or_else(|| {
            crate::CliError::Message("sync pull destination must have a directory name".to_owned())
        })?;
        let parent = destination
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent).map_err(context)?;
        let parent = std::fs::canonicalize(parent).map_err(context)?;
        let destination = parent.join(name);
        let mut stage_name = std::ffi::OsString::from(".mneme-sync-stage-");
        stage_name.push(name);
        let stage = parent.join(stage_name);
        // Ordinary pulls into an initialized workspace need no write access
        // to its parent. An interrupted restore still has a sibling stage.
        if destination
            .join(mneme_store::LEDGER_FILE)
            .try_exists()
            .map_err(context)?
            && inspect(&stage).map_err(context)?.is_none()
        {
            return Ok(None);
        }
        let mut lock_name = std::ffi::OsString::from(".mneme-sync-pull-");
        lock_name.push(name);
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(parent.join(lock_name))
            .map_err(context)?;
        lock.try_lock().map_err(|error| {
            crate::CliError::Message(format!(
                "lock sync pull at {}: {error}",
                destination.display()
            ))
        })?;
        let staging = Self {
            destination,
            stage,
            parent,
            _lock: lock,
        };
        // Repair interrupted pulls before reading (or generating) any local identity.
        staging.restore()?;
        Ok(Some(staging))
    }

    pub(super) fn prepare(&self) -> Result<Option<PathBuf>, crate::CliError> {
        self.prepare_inner().map_err(|error| self.problem(&error))
    }

    fn prepare_inner(&self) -> std::io::Result<Option<PathBuf>> {
        if let Some(metadata) = inspect(&self.destination)? {
            // Leave initialized workspaces and nonempty non-workspaces to normal engine handling.
            if !metadata.is_dir()
                || self
                    .destination
                    .join(mneme_store::LEDGER_FILE)
                    .try_exists()?
            {
                return Ok(None);
            }
            for entry in std::fs::read_dir(&self.destination)? {
                let entry = entry?;
                if entry.file_name() != "sync" || !entry.file_type()?.is_dir() {
                    return Ok(None);
                }
            }
        }
        // The recovery directory must never be an auto-deleting TempDir.
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&self.stage)?;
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

    pub(super) fn restore_after<T>(
        &self,
        result: Result<T, crate::CliError>,
    ) -> Result<T, crate::CliError> {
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
        // A sibling with foreign contents is a collision, not an abandoned pull.
        for entry in std::fs::read_dir(&self.stage)? {
            if entry?.file_name() != SAVED_SYNC {
                return Err(std::io::Error::other(
                    "unexpected recovery directory contents",
                ));
            }
        }
        let saved_sync = self.stage.join(SAVED_SYNC);
        if let Some(metadata) = inspect(&saved_sync)? {
            require_directory(&metadata)?;
            match std::fs::create_dir(&self.destination) {
                Ok(()) => sync_dir(&self.parent)?,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    require_directory(&std::fs::symlink_metadata(&self.destination)?)?;
                }
                Err(error) => return Err(error),
            }
            // No check-then-rename: even an empty concurrently created sync directory wins.
            rename_noreplace(&saved_sync, &self.destination.join("sync"))?;
            sync_dir(&self.destination)?;
            sync_dir(&self.stage)?;
        }
        // Never recurse, even for a stage left behind by an interrupted pull.
        std::fs::remove_dir(&self.stage)?;
        sync_dir(&self.parent)
    }

    fn problem(&self, error: &std::io::Error) -> crate::CliError {
        crate::CliError::Message(format!(
            "sync state staging for {}: {error}; check recovery directory {} before retrying",
            self.destination.display(),
            self.stage.display()
        ))
    }
}

fn inspect(path: &Path) -> std::io::Result<Option<std::fs::Metadata>> {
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
fn sync_dir(path: &Path) -> std::io::Result<()> {
    std::fs::File::open(path)?.sync_all()
}

#[cfg(not(unix))]
fn sync_dir(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
fn rename_noreplace(source: &Path, destination: &Path) -> std::io::Result<()> {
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
fn rename_noreplace(_source: &Path, _destination: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "atomic sync state moves are not supported on this platform",
    ))
}

#[cfg(all(
    test,
    any(target_os = "linux", target_os = "android", target_os = "macos")
))]
#[allow(unknown_lints, no_unwrap, assertion_density, clippy::unwrap_used)] // local fixtures, not production paths
mod tests {
    #[test]
    fn failed_pull_restores_original_sync_state() {
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("vault");
        let identity = destination.join("sync/identity.key");
        std::fs::create_dir_all(identity.parent().unwrap()).unwrap();
        std::fs::write(&identity, b"synthetic identity").unwrap();
        let staging = super::PullCustody::open(&destination).unwrap().unwrap();
        let saved = staging.prepare().unwrap().unwrap();
        let failure = crate::CliError::Message("synthetic pull failure".to_owned());
        let result = staging.restore_after::<()>(Err(failure));
        assert_eq!(result.unwrap_err().to_string(), "synthetic pull failure");
        assert_eq!(std::fs::read(identity).unwrap(), b"synthetic identity");
        assert!(!saved.parent().unwrap().exists());
    }

    #[test]
    fn interrupted_pull_retry_preserves_both_sides_of_sync_collision() {
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("vault");
        let target = destination.join("sync");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("state.json"), b"synthetic state").unwrap();
        let staging = super::PullCustody::open(&destination).unwrap().unwrap();
        let saved = staging.prepare().unwrap().unwrap();
        // Dropping without finalization models an interrupted pull. The next
        // pull must not replace even an empty sync directory at the destination.
        drop(staging);
        std::fs::create_dir_all(&target).unwrap();
        let error = super::PullCustody::open(&destination).err().unwrap();
        assert!(error.to_string().contains(".mneme-sync-stage-vault"));
        assert!(target.is_dir());
        assert_eq!(
            std::fs::read(saved.join("state.json")).unwrap(),
            b"synthetic state"
        );
        std::fs::remove_dir(&target).unwrap();

        let _retry = super::PullCustody::open(&destination).unwrap();
        assert_eq!(
            std::fs::read(target.join("state.json")).unwrap(),
            b"synthetic state"
        );
        assert!(!saved.parent().unwrap().exists());
    }
}

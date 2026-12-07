//! Staging an external source file into the managed working tree.

use std::io::Read;

/// Validate a logical document path against the canonical relative path rule
/// before touching the filesystem.
pub(super) fn validate_logical_path(path: &str) -> Result<std::path::PathBuf, crate::CliError> {
    mneme_store::payload::validate_relative_path(path)
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

/// Confirm the workspace working tree admits the validated relative path and
/// return the resolved working-tree target path.
pub(super) fn resolve_working_target(
    root: &std::path::Path,
    relative: &std::path::Path,
    raw_path: &str,
) -> Result<std::path::PathBuf, crate::CliError> {
    let tree = mneme_store::payload::WorkingTree::of(root)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    if !tree.admits(relative) {
        return Err(crate::CliError::Message(
            mneme_store::Failure::PathEscapes(raw_path.to_owned()).to_string(),
        ));
    }
    Ok(tree.directory(root).join(relative))
}

/// Read an external regular file with a hard upper bound matching the store's
/// working-file cap.
pub(super) fn read_external_source(source: &std::path::Path) -> Result<Vec<u8>, crate::CliError> {
    let metadata = std::fs::metadata(source)
        .map_err(|error| crate::CliError::Message(format!("{}: {error}", source.display())))?;
    if !metadata.is_file() {
        return Err(crate::CliError::Message(format!(
            "{}: source path is not a regular file",
            source.display()
        )));
    }
    if metadata.len() > mneme_store::payload::MAX_WORKING_FILE_BYTES {
        return Err(source_too_large(source));
    }
    let file = std::fs::File::open(source)
        .map_err(|error| crate::CliError::Message(format!("{}: {error}", source.display())))?;
    let opened_meta = file
        .metadata()
        .map_err(|error| crate::CliError::Message(format!("{}: {error}", source.display())))?;
    if !opened_meta.is_file() {
        return Err(crate::CliError::Message(format!(
            "{}: source path is not a regular file",
            source.display()
        )));
    }
    let limit = mneme_store::payload::MAX_WORKING_FILE_BYTES.saturating_add(1);
    let mut bytes = Vec::new();
    file.take(limit)
        .read_to_end(&mut bytes)
        .map_err(|error| crate::CliError::Message(format!("{}: {error}", source.display())))?;
    let byte_len = u64::try_from(bytes.len()).map_err(|_| source_too_large(source))?;
    if byte_len > mneme_store::payload::MAX_WORKING_FILE_BYTES {
        return Err(source_too_large(source));
    }
    Ok(bytes)
}

/// Atomically publish `bytes` into the workspace working tree at `raw_path`,
/// skipping the write when `source` already resolves to the exact same regular
/// file as `target`.
pub(super) fn publish_if_distinct(
    root: &std::path::Path,
    raw_path: &str,
    source: &std::path::Path,
    target: &std::path::Path,
    bytes: &[u8],
) -> Result<(), crate::CliError> {
    if is_same_regular_file(source, target)? {
        return Ok(());
    }
    mneme_store::payload::publish_working_file(root, raw_path, bytes)
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

fn is_same_regular_file(
    source: &std::path::Path,
    target: &std::path::Path,
) -> Result<bool, crate::CliError> {
    let Ok(target_meta) = std::fs::symlink_metadata(target) else {
        return Ok(false);
    };
    if target_meta.file_type().is_symlink() || !target_meta.is_file() {
        return Ok(false);
    }
    let canonical_source = std::fs::canonicalize(source)
        .map_err(|error| crate::CliError::Message(format!("{}: {error}", source.display())))?;
    let canonical_target = std::fs::canonicalize(target)
        .map_err(|error| crate::CliError::Message(format!("{}: {error}", target.display())))?;
    Ok(canonical_source == canonical_target)
}

fn source_too_large(source: &std::path::Path) -> crate::CliError {
    crate::CliError::Message(format!(
        "{}: source file exceeds maximum size of {} bytes",
        source.display(),
        mneme_store::payload::MAX_WORKING_FILE_BYTES
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn validate_logical_path_rejects_traversal_absolute_and_noncanonical_paths() {
        for bad in [
            "",
            ".",
            "..",
            "../escape.adoc",
            "docs/../escape.adoc",
            "/abs/path.adoc",
            "docs//note.adoc",
            "docs/./note.adoc",
            "docs\\note.adoc",
            "docs/note.adoc/",
            "docs/note\0.adoc",
        ] {
            assert!(
                super::validate_logical_path(bad).is_err(),
                "expected rejection for {bad:?}"
            );
        }
        assert!(super::validate_logical_path("docs/vault/note.adoc").is_ok());
    }

    #[test]
    fn read_external_source_rejects_missing_and_directory_paths()
    -> Result<(), Box<dyn std::error::Error>> {
        let scratch = tempfile::tempdir()?;
        let missing = scratch.path().join("missing.adoc");
        assert!(super::read_external_source(&missing).is_err());
        assert!(super::read_external_source(scratch.path()).is_err());

        let file = scratch.path().join("note.adoc");
        std::fs::write(&file, b"= Note\n\nBody.\n")?;
        let bytes = super::read_external_source(&file).map_err(|error| error.to_string())?;
        assert_eq!(bytes, b"= Note\n\nBody.\n");
        Ok(())
    }

    #[test]
    fn publish_if_distinct_skips_same_file_and_writes_distinct_file()
    -> Result<(), Box<dyn std::error::Error>> {
        let scratch = tempfile::tempdir()?;
        let root = scratch.path().join("workspace");
        std::fs::create_dir_all(root.join("working/docs"))?;
        let target = root.join("working/docs/note.adoc");
        std::fs::write(&target, b"= Same\n\nOriginal.\n")?;

        // Passing the working file itself must skip overwriting without truncating.
        super::publish_if_distinct(
            &root,
            "docs/note.adoc",
            &target,
            &target,
            b"= Different\n\nShould not overwrite when same canonical path.\n",
        )
        .map_err(|error| error.to_string())?;
        assert_eq!(std::fs::read(&target)?, b"= Same\n\nOriginal.\n");

        // Passing a distinct external file atomically publishes into nested directories.
        let external = scratch.path().join("external.adoc");
        std::fs::write(&external, b"= External\n\nFresh content.\n")?;
        let nested_target = root.join("working/docs/vault/deep/note.adoc");
        super::publish_if_distinct(
            &root,
            "docs/vault/deep/note.adoc",
            &external,
            &nested_target,
            b"= External\n\nFresh content.\n",
        )
        .map_err(|error| error.to_string())?;
        assert_eq!(
            std::fs::read(&nested_target)?,
            b"= External\n\nFresh content.\n"
        );
        Ok(())
    }
}

//! Best-effort local ignore setup. These files cannot prove what a sync tool uploads.

use std::io::{Read, Write};

const IGNORE_FILES: [&str; 2] = [".gitignore", ".stignore"];
const IGNORE_BYTE_LIMIT: u64 = 1024 * 1024;

/// Install the rules before creating the workspace. Failure is visible, not
/// a reason to prevent the reader from opening their own notes.
pub(in crate::notes) fn prepare(folder: &std::path::Path) -> Option<String> {
    let (_, mut warnings) = install(folder);
    if let Some(warning) = sync_warning(folder) {
        warnings.push(warning);
    }
    (!warnings.is_empty()).then(|| format!("Workspace sync warning: {}", warnings.join(" · ")))
}

pub(super) fn install(folder: &std::path::Path) -> (Vec<String>, Vec<String>) {
    let mut written = Vec::with_capacity(IGNORE_FILES.len());
    let mut warnings = Vec::with_capacity(IGNORE_FILES.len().saturating_add(1));
    for name in IGNORE_FILES {
        match install_rule(&folder.join(name)) {
            Ok(true) => written.push(name.to_owned()),
            Ok(false) => {}
            Err(error) => {
                warnings.push(format!("could not add the .mneme rule to {name}: {error}"))
            }
        }
    }
    (written, warnings)
}

fn install_rule(path: &std::path::Path) -> std::io::Result<bool> {
    match open_existing(path, IgnoreAccess::Read) {
        Ok(mut file) => {
            if rule_update(&mut file)?.is_none() {
                return Ok(false);
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
            {
                Ok(mut file) => {
                    writeln!(file, "{}", mneme_notes::vault::sync::WORKSPACE_IGNORE_LINE)?;
                    return Ok(true);
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(error) => return Err(error),
    }
    // Recheck on the append handle. Do not replace or truncate user rules.
    let mut file = open_existing(path, IgnoreAccess::Append)?;
    let Some(update) = rule_update(&mut file)? else {
        return Ok(false);
    };
    file.write_all(update.as_bytes())?;
    Ok(true)
}

fn rule_update(file: &mut std::fs::File) -> std::io::Result<Option<&'static str>> {
    let mut text = String::new();
    let length_bytes = file
        .take(IGNORE_BYTE_LIMIT.saturating_add(1))
        .read_to_string(&mut text)?;
    if u64::try_from(length_bytes).is_ok_and(|length_bytes| length_bytes > IGNORE_BYTE_LIMIT) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "ignore file is over 1 MiB",
        ));
    }
    Ok(mneme_notes::vault::sync::ignore_addition(&text))
}

#[derive(Clone, Copy)]
enum IgnoreAccess {
    Read,
    Append,
}

fn open_existing(path: &std::path::Path, access: IgnoreAccess) -> std::io::Result<std::fs::File> {
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err(not_regular());
    }
    let file = open_rule_file(path, access)?;
    if !file.metadata()?.is_file() {
        return Err(not_regular());
    }
    Ok(file)
}

fn not_regular() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        "ignore path is not a regular file",
    )
}

#[cfg(unix)]
fn open_rule_file(path: &std::path::Path, access: IgnoreAccess) -> std::io::Result<std::fs::File> {
    let flags = match access {
        IgnoreAccess::Read => rustix::fs::OFlags::RDONLY,
        IgnoreAccess::Append => rustix::fs::OFlags::RDWR | rustix::fs::OFlags::APPEND,
    };
    let fd = rustix::fs::open(
        path,
        flags
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::NONBLOCK
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )?;
    Ok(std::fs::File::from(fd))
}

#[cfg(not(unix))]
fn open_rule_file(path: &std::path::Path, access: IgnoreAccess) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .read(true)
        .append(matches!(access, IgnoreAccess::Append))
        .open(path)
}

fn sync_warning(folder: &std::path::Path) -> Option<String> {
    let resolved = std::fs::canonicalize(folder).ok()?;
    for ancestor in resolved.ancestors() {
        let name = ancestor.file_name().and_then(std::ffi::OsStr::to_str);
        if let Some(warning) = name.and_then(provider_warning) {
            return Some(warning.to_owned());
        }
        if ancestor != resolved && ancestor.join(".stfolder").is_dir() {
            return Some(format!(
                "Syncthing appears to sync {}. Exclude this vault's .mneme in that root's .stignore.",
                ancestor.display()
            ));
        }
    }
    None
}

fn provider_warning(name: &str) -> Option<&'static str> {
    if name.eq_ignore_ascii_case("com~apple~CloudDocs") || name.eq_ignore_ascii_case("iCloud Drive")
    {
        return Some(
            "This looks like iCloud Drive, which cannot exclude .mneme. Move the vault outside iCloud Drive.",
        );
    }
    if name.eq_ignore_ascii_case("Dropbox")
        || name.starts_with("Dropbox (")
        || name.starts_with("Dropbox-")
    {
        return Some(
            "This looks like Dropbox. Set and verify its com.dropbox.ignored attribute on .mneme before syncing.",
        );
    }
    let provider = name
        .split_once(" - ")
        .map_or(name, |(provider, _)| provider);
    if provider.eq_ignore_ascii_case("OneDrive")
        || name.eq_ignore_ascii_case("Nextcloud")
        || name.eq_ignore_ascii_case("CloudStorage")
    {
        return Some(
            "This looks like a cloud sync folder. Exclude .mneme in the sync client or move the vault outside the synced folder.",
        );
    }
    None
}

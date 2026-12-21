//! Host, storage and build identity of one run.

type Result<T, E = Box<dyn std::error::Error>> = super::Result<T, E>;

/// The domain separating this tool's host identity from other digests of the
/// machine id.
const HOST_ID_DOMAIN: &str = "mneme.first-journey-host\0";

/// The domain separating this tool's storage identity from other digests of
/// mounts.
const STORAGE_ID_DOMAIN: &str = "mneme.first-journey-storage\0";

const MACHINE_ID_FILE: &str = "/etc/machine-id";

const MOUNTINFO_FILE: &str = "/proc/self/mountinfo";

const NANOS_PER_SECOND: u64 = 1_000_000_000;

/// What a build compiled in, bound to the executable digest.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildIdentity {
    /// SHA-256 of the executable that ran.
    pub executable_sha256: String,
    /// The mneme-core revision the compiled lockfile pins.
    pub compiled_engine_rev: String,
    /// Where the build script read the source revisions below.
    pub source_origin: SourceOrigin,
    /// The app's revision when the build script last ran for this build.
    pub build_source_rev: String,
    /// Whether the app's working tree differed from that HEAD at the same
    /// time: a modified tracked file or an untracked file that is not ignored.
    pub build_source_dirty: Option<bool>,
    /// The revision of the `vendor/rats` path dependency the build compiled.
    pub rats_rev: String,
    /// Whether the `vendor/rats` working tree differed from that revision: a
    /// modified tracked file or an untracked file that is not ignored.
    pub rats_dirty: Option<bool>,
    /// The rats revision `flake.nix` pins.
    pub rats_pinned_rev: String,
    /// BLAKE3 of the lockfile the build compiled against.
    pub cargo_lock_blake3: String,
}

/// Where `build.rs` read the source revisions it compiled in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum SourceOrigin {
    /// The app checkout's and `vendor/rats`'s own git repositories.
    Git,
    /// `MNEME_APP_REV` and `MNEME_RATS_REV`, set by a builder that compiles
    /// immutable inputs fixed by those revisions, each confirmed by its
    /// repository's clean HEAD.
    BuildInput,
    /// `MNEME_APP_REV` and `MNEME_RATS_REV` without git to confirm at least
    /// one of them, as in a Nix sandbox: the revisions are the builder's
    /// claim, and the unconfirmed tree's cleanliness is unknown.
    UnverifiedBuildInput,
    /// Neither, so every revision is unknown.
    Unknown,
}

/// Host and build identity of one run.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostMetadata {
    pub timestamp_unix_s: u64,
    /// SHA-256 of this tool's domain and the host's `/etc/machine-id`, so
    /// reports from one benchmark host can be matched without publishing the
    /// machine id; `None` when the host has none.
    pub host_id: Option<String>,
    pub load1_centis: Option<u64>,
    /// The file system type of the mount holding the vault root.
    pub filesystem: Option<String>,
    /// The file system type of the mount holding the vault's `.mneme` ledger
    /// directory, which serves the timed commits.
    pub ledger_filesystem: Option<String>,
    /// Whether the vault root and its `.mneme` ledger are on different mounts
    /// or devices, or any mount sits beneath either of them (such as a dataset
    /// at `.mneme/blobs`); `None` when either mount is unknown.
    pub storage_split: Option<bool>,
    /// [`VaultStorage::storage_id`]: SHA-256 of this tool's domain and the
    /// file system type and source (for ZFS, the dataset) of both the vault
    /// root's and the ledger's mount, so tiers measured on one storage layout
    /// can be matched without publishing a dataset name; `None` when either
    /// mount is unknown.
    pub storage_id: Option<String>,
    pub platform: String,
    pub build: BuildIdentity,
}

impl BuildIdentity {
    /// The identity of `executable` and of the build compiled into this crate.
    pub fn of_executable(executable: &std::path::Path) -> Result<Self> {
        let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
        std::io::copy(&mut std::fs::File::open(executable)?, &mut hasher)?;
        let source = compiled_source();
        Ok(BuildIdentity {
            executable_sha256: format!("{:x}", sha2::Digest::finalize(hasher)),
            compiled_engine_rev: mneme_build_info::engine_rev().to_owned(),
            source_origin: source.origin,
            build_source_rev: source.app_rev.to_owned(),
            build_source_dirty: source.app_dirty,
            rats_rev: source.rats_rev.to_owned(),
            rats_dirty: source.rats_dirty,
            rats_pinned_rev: source.rats_pinned_rev.to_owned(),
            cargo_lock_blake3: mneme_build_info::lock_blake3().to_owned(),
        })
    }
}

/// The source revisions and cleanliness readings `build.rs` compiled in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CompiledSource {
    origin: SourceOrigin,
    /// The app's revision.
    app_rev: &'static str,
    /// Whether the app's working tree differed from `app_rev`.
    app_dirty: Option<bool>,
    /// The `vendor/rats` revision the build compiled.
    rats_rev: &'static str,
    /// Whether the `vendor/rats` working tree differed from `rats_rev`.
    rats_dirty: Option<bool>,
    /// The rats revision `flake.nix` pins.
    rats_pinned_rev: &'static str,
}

fn compiled_dirty(text: &str) -> Option<bool> {
    match text {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// What `mneme-build-info`'s `build.rs` compiled in.
fn compiled_source() -> CompiledSource {
    let origin = match mneme_build_info::source_origin() {
        "git" => SourceOrigin::Git,
        "build_input" => SourceOrigin::BuildInput,
        "unverified_build_input" => SourceOrigin::UnverifiedBuildInput,
        _ => SourceOrigin::Unknown,
    };
    CompiledSource {
        origin,
        app_rev: mneme_build_info::source_rev(),
        app_dirty: compiled_dirty(mneme_build_info::source_dirty()),
        rats_rev: mneme_build_info::rats_rev(),
        rats_dirty: compiled_dirty(mneme_build_info::rats_dirty()),
        rats_pinned_rev: mneme_build_info::rats_pin(),
    }
}

impl HostMetadata {
    /// Capture the host identity for a run of `executable` against `vault`,
    /// including the mounts holding the vault root and its `.mneme` ledger
    /// and any mount beneath either.
    pub fn capture(vault: &std::path::Path, executable: &std::path::Path) -> Result<Self> {
        let nanos = mneme_store::Clock::now(&mneme_store::SystemClock).nanos();
        let mountinfo = std::fs::read_to_string(MOUNTINFO_FILE).unwrap_or_default();
        let root = mountinfo_path(vault);
        let ledger = mountinfo_path(&vault.join(mneme_store::FOLDER_WORKSPACE_DIRECTORY));
        let storage = root
            .as_deref()
            .zip(ledger.as_deref())
            .and_then(|(root, ledger)| VaultStorage::of_paths(&mountinfo, root, ledger));
        let (filesystem, ledger_filesystem) = match &storage {
            Some(storage) => (
                Some(storage.root.filesystem.clone()),
                Some(storage.ledger.filesystem.clone()),
            ),
            None => (
                filesystem_of(&mountinfo, root.as_deref()),
                filesystem_of(&mountinfo, ledger.as_deref()),
            ),
        };
        debug_assert!(
            storage.is_none() || filesystem.is_some(),
            "a known storage layout has a known vault-root file system"
        );
        debug_assert!(
            storage.is_none() || ledger_filesystem.is_some(),
            "a known storage layout has a known ledger file system"
        );
        Ok(HostMetadata {
            timestamp_unix_s: nanos.max(0).unsigned_abs() / NANOS_PER_SECOND,
            host_id: host_id(),
            load1_centis: super::profiler::load1_centis(),
            filesystem,
            ledger_filesystem,
            storage_split: storage.as_ref().map(VaultStorage::is_split),
            storage_id: storage.as_ref().map(VaultStorage::storage_id),
            platform: format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS),
            build: BuildIdentity::of_executable(executable)?,
        })
    }
}

/// This tool's identity of the host: SHA-256 of [`HOST_ID_DOMAIN`] and the
/// trimmed `/etc/machine-id`, or `None` when the host has no machine id.
fn host_id() -> Option<String> {
    let machine = std::fs::read_to_string(MACHINE_ID_FILE).ok()?;
    let machine = machine.trim();
    if machine.is_empty() {
        return None;
    }
    Some(super::sha256_hex(
        format!("{HOST_ID_DOMAIN}{machine}").as_bytes(),
    ))
}

/// The mount holding a path, from Linux mountinfo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    /// The `major:minor` device of the mounted file system.
    pub device: String,
    /// The file system type, such as `zfs`.
    pub filesystem: String,
    /// The mount source as mountinfo spells it: for ZFS, the dataset.
    pub source: String,
}

/// The two mounts serving a vault's timed I/O: the one holding the vault
/// root (its note files) and the one holding its `.mneme` ledger directory
/// (its commits), and whether any other mount sits beneath either of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultStorage {
    pub root: Mount,
    pub ledger: Mount,
    /// Whether any mount point lies strictly beneath the vault root or its
    /// ledger directory, such as a dataset mounted at `.mneme/blobs`, so some
    /// of the timed I/O is served by storage neither mount above names.
    pub has_nested_mount: bool,
}

impl VaultStorage {
    /// The storage of the vault at `vault`, an absolute path spelled as
    /// mountinfo spells it, as `mountinfo` describes it.
    pub fn in_mountinfo(mountinfo: &str, vault: &std::path::Path) -> Option<Self> {
        let ledger = vault.join(mneme_store::FOLDER_WORKSPACE_DIRECTORY);
        Self::of_paths(mountinfo, vault, &ledger)
    }

    /// The storage of a vault root and ledger directory, both absolute paths
    /// spelled as mountinfo spells them; `None` when either mount is unknown
    /// or a mountinfo line is malformed.
    fn of_paths(mountinfo: &str, root: &std::path::Path, ledger: &std::path::Path) -> Option<Self> {
        let has_nested_mount =
            has_mount_beneath(mountinfo, root)? || has_mount_beneath(mountinfo, ledger)?;
        Some(VaultStorage {
            root: mount_in(mountinfo, root)?,
            ledger: mount_in(mountinfo, ledger)?,
            has_nested_mount,
        })
    }

    /// SHA-256 of this tool's storage domain and the file system type and
    /// source of both mounts: equal for two vaults laid out on the same
    /// datasets, different when either the root's or the ledger's dataset or
    /// pool differs, and free of the datasets' names.
    pub fn storage_id(&self) -> String {
        let (root, ledger) = (&self.root, &self.ledger);
        super::sha256_hex(
            format!(
                "{STORAGE_ID_DOMAIN}{}\0{}\0{}\0{}",
                root.filesystem, root.source, ledger.filesystem, ledger.source
            )
            .as_bytes(),
        )
    }

    /// Whether the vault root and its ledger are on different mounts or
    /// devices, or another mount sits beneath either, so the timed note-file
    /// and commit I/O are served by more than one storage.
    pub fn is_split(&self) -> bool {
        let (root, ledger) = (&self.root, &self.ledger);
        self.has_nested_mount
            || [
                (&root.device, &ledger.device),
                (&root.filesystem, &ledger.filesystem),
                (&root.source, &ledger.source),
            ]
            .into_iter()
            .any(|(root_field, ledger_field)| root_field != ledger_field)
    }
}

/// `path` as mountinfo spells paths: space, tab, newline and backslash as
/// octal escapes.
fn mountinfo_spelling(path: &std::path::Path) -> Option<String> {
    let text = path.to_str()?;
    Some(
        text.replace('\\', "\\134")
            .replace(' ', "\\040")
            .replace('\t', "\\011")
            .replace('\n', "\\012"),
    )
}

/// One mountinfo line's fields, borrowed from the line.
#[derive(Clone, Copy)]
struct MountLine<'a> {
    point: &'a str,
    device: &'a str,
    filesystem: &'a str,
    source: &'a str,
}

impl<'a> MountLine<'a> {
    /// The fields of one mountinfo line, or `None` when it is malformed.
    fn parse(line: &'a str) -> Option<Self> {
        let (mount, rest) = line.split_once(" - ")?;
        let mut fields = mount.split(' ');
        let device = fields.nth(2)?;
        let point = fields.nth(1)?;
        let mut fields = rest.split(' ');
        let (filesystem, source) = (fields.next()?, fields.next()?);
        Some(MountLine {
            point,
            device,
            filesystem,
            source,
        })
    }
}

/// The mount in `mountinfo` holding `path`, an absolute path spelled as
/// mountinfo spells it (octal escapes): the longest matching mount point,
/// the last mounted on a tie.
pub fn mount_in(mountinfo: &str, path: &std::path::Path) -> Option<Mount> {
    let mut best: Option<MountLine<'_>> = None;
    for line in mountinfo.lines() {
        let mount = MountLine::parse(line)?;
        let is_longer = best.is_none_or(|best| mount.point.len() >= best.point.len());
        if is_longer && path.starts_with(mount.point) {
            best = Some(mount);
        }
    }
    let best = best?;
    debug_assert!(
        path.starts_with(best.point),
        "the chosen mount point holds the path"
    );
    debug_assert!(
        best.point.len() <= path.as_os_str().len(),
        "a mount point is no longer than a path it holds"
    );
    Some(Mount {
        device: best.device.to_owned(),
        filesystem: best.filesystem.to_owned(),
        source: best.source.to_owned(),
    })
}

/// Whether any mount point in `mountinfo` lies strictly beneath `path`, both
/// spelled as mountinfo spells paths; `None` when a line is malformed.
fn has_mount_beneath(mountinfo: &str, path: &std::path::Path) -> Option<bool> {
    mountinfo.lines().try_fold(false, |is_found, line| {
        let point = std::path::Path::new(MountLine::parse(line)?.point);
        Some(is_found || (point != path && point.starts_with(path)))
    })
}

/// `path` with symlinks resolved, spelled as mountinfo spells paths.
fn mountinfo_path(path: &std::path::Path) -> Option<std::path::PathBuf> {
    mountinfo_spelling(&std::fs::canonicalize(path).ok()?).map(std::path::PathBuf::from)
}

/// The file system type of the mount holding `path` in `mountinfo`.
fn filesystem_of(mountinfo: &str, path: Option<&std::path::Path>) -> Option<String> {
    mount_in(mountinfo, path?).map(|mount| mount.filesystem)
}

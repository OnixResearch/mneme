//! Declared-local context projection. This is not a Cairn policy evaluator.
//! Generated constraints and native ADRs are read-only owner projections;
//! recalling them cannot grant Mneme/Kiln/Lattice authority.

use serde::{Deserialize, Serialize};

pub const MAX_ENTRIES: usize = 64;
pub const MAX_FILE_BYTES: usize = 65_536;
pub const MAX_TOTAL_BYTES: usize = 262_144;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Root {
    Project,
    Lifecycle,
}

/// Only explicitly declared paths are opened. A declaration cannot claim to be
/// generated policy. Optional absence is visible and nonblocking.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileRef {
    pub id: String,
    pub source_root: Root,
    pub path: String,
    pub required: bool,
    pub priority: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Guidance {
    pub id: String,
    pub text: String,
    pub priority: i32,
}

/// Identity-bound native context/ADR copied by its owner into the workspace as
/// a declared local projection. This preserves the owner's class and revision,
/// never asserts that Mneme enforced that policy or accepted that ADR.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnerProjection {
    pub id: String,
    pub source_root: Root,
    pub path: String,
    pub expected_digest: String,
    pub owner: mneme_notes::direction::NativeRef,
    pub authority: mneme_notes::direction::selection::Authority,
    pub priority: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub version: u32,
    pub policy_identity: String,
    pub project_identity: String,
    pub files: Vec<FileRef>,
    pub guidance: Vec<Guidance>,
    pub owner_projections: Vec<OwnerProjection>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub source_root: Option<Root>,
    pub path: Option<String>,
    pub required: bool,
    pub priority: i32,
    pub authority: mneme_notes::direction::selection::Authority,
    pub owner: Option<mneme_notes::direction::NativeRef>,
    pub status: String,
    pub byte_length: Option<usize>,
    pub sha256: Option<String>,
    pub text: Option<String>,
    pub enforced_here: bool,
}

/// Portable entries cannot carry text or absolute paths. This type, rather
/// than stripping fields from arbitrary JSON, enforces that omission rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortableEntry {
    pub id: String,
    pub source_root: Option<Root>,
    pub path: Option<String>,
    pub required: bool,
    pub authority: mneme_notes::direction::selection::Authority,
    pub owner: Option<mneme_notes::direction::NativeRef>,
    pub status: String,
    pub byte_length: Option<usize>,
    pub sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Result {
    pub format: String,
    pub version: u32,
    pub policy_identity: String,
    pub project_identity: String,
    pub valid: bool,
    pub entries: Vec<Entry>,
    pub portable: Vec<PortableEntry>,
    pub local_identity: String,
    pub portable_identity: String,
    pub non_claims: Vec<String>,
}

/// No implicit file discovery, URL fetch, command execution or transitive read.
pub fn inspect(
    project: &std::path::Path,
    lifecycle: Option<&std::path::Path>,
    request: &Request,
) -> std::result::Result<Result, String> {
    check_request(request)?;
    let roots = Roots { project, lifecycle };
    let mut collected = Collected {
        ids: std::collections::BTreeSet::new(),
        bytes: 0,
    };
    let mut entries = Vec::with_capacity(
        request.files.len() + request.owner_projections.len() + request.guidance.len(),
    );
    entries.extend(declared_files(roots, request, &mut collected)?);
    entries.extend(owner_projections(roots, request, &mut collected)?);
    entries.extend(guidance_entries(request, &mut collected)?);
    entries.sort_by(entry_order);
    projection(request, entries)
}

/// The request's version, entry count and identities.
fn check_request(request: &Request) -> std::result::Result<(), String> {
    if request.version != 1
        || request.files.len() + request.guidance.len() + request.owner_projections.len()
            > MAX_ENTRIES
    {
        return Err("unsupported or overbound local context request".to_owned());
    }
    for identity in [&request.policy_identity, &request.project_identity] {
        if identity.trim().is_empty() || identity.len() > 4096 || identity.contains('\0') {
            return Err("local context policy/project identity is invalid".to_owned());
        }
    }
    Ok(())
}

/// The roots a declared entry may name; a lifecycle root is optional.
#[derive(Clone, Copy)]
struct Roots<'a> {
    project: &'a std::path::Path,
    lifecycle: Option<&'a std::path::Path>,
}

impl Roots<'_> {
    /// Read one declared file below its selected root.
    fn read(&self, root: &Root, path: &str) -> std::result::Result<String, String> {
        let selected = match root {
            Root::Project => Some(self.project),
            Root::Lifecycle => self.lifecycle,
        };
        selected
            .ok_or_else(|| "selected lifecycle root unavailable".to_owned())
            .and_then(|root| read_local(root, path))
    }
}

/// Identities declared so far and the text bytes their entries charge.
struct Collected {
    ids: std::collections::BTreeSet<String>,
    bytes: usize,
}

/// Declared project and lifecycle files: project facts.
fn declared_files(
    roots: Roots<'_>,
    request: &Request,
    collected: &mut Collected,
) -> std::result::Result<Vec<Entry>, String> {
    request
        .files
        .iter()
        .map(|reference| {
            unique_id(&mut collected.ids, &reference.id)?;
            let read = roots.read(&reference.source_root, &reference.path);
            file_entry(
                Declared {
                    id: &reference.id,
                    root: reference.source_root.clone(),
                    path: &reference.path,
                    required: reference.required,
                    priority: reference.priority,
                    authority: mneme_notes::direction::selection::Authority::ProjectFact,
                    owner: None,
                },
                read,
                &mut collected.bytes,
            )
        })
        .collect()
}

/// Native owner projections: required, with the owner's authority, and only
/// while their bytes still have the digest the request declares.
fn owner_projections(
    roots: Roots<'_>,
    request: &Request,
    collected: &mut Collected,
) -> std::result::Result<Vec<Entry>, String> {
    request
        .owner_projections
        .iter()
        .map(|reference| {
            unique_id(&mut collected.ids, &reference.id)?;
            reference.owner.validate()?;
            let read = roots
                .read(&reference.source_root, &reference.path)
                .and_then(|text| {
                    if mneme_core::ContentDigest::of_source_bytes(text.as_bytes()).to_hex()
                        != reference.expected_digest
                    {
                        Err("native context/ADR projection digest changed".to_owned())
                    } else {
                        Ok(text)
                    }
                });
            file_entry(
                Declared {
                    id: &reference.id,
                    root: reference.source_root.clone(),
                    path: &reference.path,
                    required: true,
                    priority: reference.priority,
                    authority: reference.authority,
                    owner: Some(reference.owner.clone()),
                },
                read,
                &mut collected.bytes,
            )
        })
        .collect()
}

/// Inline advisory guidance, charged to the same aggregate byte bound.
fn guidance_entries(
    request: &Request,
    collected: &mut Collected,
) -> std::result::Result<Vec<Entry>, String> {
    request
        .guidance
        .iter()
        .map(|guidance| {
            unique_id(&mut collected.ids, &guidance.id)?;
            if guidance.text.len() > MAX_FILE_BYTES || guidance.text.contains('\0') {
                return Err("advisory guidance exceeds text bounds".to_owned());
            }
            collected.bytes += guidance.text.len();
            if collected.bytes > MAX_TOTAL_BYTES {
                return Err("local context aggregate byte bound exceeded".to_owned());
            }
            Ok(Entry {
                id: guidance.id.clone(),
                source_root: None,
                path: None,
                required: false,
                priority: guidance.priority,
                authority: mneme_notes::direction::selection::Authority::AdvisoryGuidance,
                owner: None,
                status: "available".to_owned(),
                byte_length: Some(guidance.text.len()),
                sha256: Some(
                    mneme_core::ContentDigest::of_source_bytes(guidance.text.as_bytes()).to_hex(),
                ),
                text: Some(guidance.text.clone()),
                enforced_here: false,
            })
        })
        .collect()
}

/// Authority class first, then priority, root, path and identity.
fn entry_order(left: &Entry, right: &Entry) -> std::cmp::Ordering {
    authority_order(left.authority)
        .cmp(&authority_order(right.authority))
        .then_with(|| left.priority.cmp(&right.priority))
        .then_with(|| root_order(&left.source_root).cmp(&root_order(&right.source_root)))
        .then_with(|| left.path.cmp(&right.path))
        .then_with(|| left.id.cmp(&right.id))
}

/// The local projection with text and the portable one without, each with
/// its identity; a required entry without text leaves the request invalid.
fn projection(request: &Request, entries: Vec<Entry>) -> std::result::Result<Result, String> {
    let is_valid = entries
        .iter()
        .all(|entry| !entry.required || entry.text.is_some());
    let portable: Vec<_> = entries
        .iter()
        .map(|entry| PortableEntry {
            id: entry.id.clone(),
            source_root: entry.source_root.clone(),
            path: entry.path.clone(),
            required: entry.required,
            authority: entry.authority,
            owner: entry.owner.clone(),
            status: entry.status.clone(),
            byte_length: entry.byte_length,
            sha256: entry.sha256.clone(),
        })
        .collect();
    let portable_bytes = serde_json::to_vec(&(
        &request.policy_identity,
        &request.project_identity,
        &portable,
    ))
    .map_err(|error| error.to_string())?;
    let local_bytes = serde_json::to_vec(&(
        &request.policy_identity,
        &request.project_identity,
        &entries,
    ))
    .map_err(|error| error.to_string())?;
    Ok(Result { format: "mneme.declared-local-context".to_owned(), version: 1,
        policy_identity: request.policy_identity.clone(), project_identity: request.project_identity.clone(),
        valid: is_valid, entries, portable,
        local_identity: mneme_core::ContentDigest::of_source_bytes(&local_bytes).to_hex(),
        portable_identity: mneme_core::ContentDigest::of_source_bytes(&portable_bytes).to_hex(),
        non_claims: vec!["native authority classes are owner-reported, read-only and not enforced here".to_owned(),
            "this projection is not a Cairn checked configuration, gate, permission or acceptance receipt".to_owned(),
            "Mneme SHA-256 file identity does not replace the owner's BLAKE3 or ADR revision identity".to_owned(),
            "portable projection omits raw text and absolute checkout paths; secrecy and truth unproven".to_owned()] })
}

fn unique_id(
    ids: &mut std::collections::BTreeSet<String>,
    id: &str,
) -> std::result::Result<(), String> {
    if id.is_empty() || id.len() > 128 || !ids.insert(id.to_owned()) {
        Err("invalid or duplicate declared context id".to_owned())
    } else {
        Ok(())
    }
}

fn authority_order(authority: mneme_notes::direction::selection::Authority) -> u8 {
    match authority {
        mneme_notes::direction::selection::Authority::PolicyConstraint => 0,
        mneme_notes::direction::selection::Authority::ProjectFact => 1,
        mneme_notes::direction::selection::Authority::AdvisoryGuidance => 2,
    }
}

fn root_order(root: &Option<Root>) -> u8 {
    match root {
        Some(Root::Project) => 0,
        Some(Root::Lifecycle) => 1,
        None => 2,
    }
}

/// What a request declares about one local file entry.
struct Declared<'a> {
    id: &'a str,
    root: Root,
    path: &'a str,
    required: bool,
    priority: i32,
    authority: mneme_notes::direction::selection::Authority,
    owner: Option<mneme_notes::direction::NativeRef>,
}

/// One declared file's entry, charging its text to the aggregate `bytes`.
fn file_entry(
    declared: Declared<'_>,
    read: std::result::Result<String, String>,
    bytes: &mut usize,
) -> std::result::Result<Entry, String> {
    safe_path(declared.path)?;
    let (status, text, length, digest) = match read {
        Ok(text) => {
            *bytes += text.len();
            if *bytes > MAX_TOTAL_BYTES {
                return Err("local context aggregate byte bound exceeded".to_owned());
            }
            let digest = mneme_core::ContentDigest::of_source_bytes(text.as_bytes()).to_hex();
            let length = text.len();
            (
                "available".to_owned(),
                Some(text),
                Some(length),
                Some(digest),
            )
        }
        Err(reason) => (format!("unavailable: {reason}"), None, None, None),
    };
    Ok(Entry {
        id: declared.id.to_owned(),
        source_root: Some(declared.root),
        path: Some(declared.path.to_owned()),
        required: declared.required,
        priority: declared.priority,
        authority: declared.authority,
        owner: declared.owner,
        status,
        byte_length: length,
        sha256: digest,
        text,
        enforced_here: false,
    })
}

fn safe_path(path: &str) -> std::result::Result<(), String> {
    if path.is_empty()
        || path.len() > 4096
        || path.contains([
            '\\', ':', '*', '?', '[', ']', '$', '`', ';', '\0', '\n', '\r',
        ])
        || path
            .split('/')
            .any(|piece| piece.is_empty() || matches!(piece, "." | ".."))
        || std::path::Path::new(path)
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        Err("declared context requires one safe relative local file; URLs/traversal/globs/expansion unsupported".to_owned())
    } else {
        Ok(())
    }
}

#[cfg(unix)]
fn read_local(root: &std::path::Path, path: &str) -> std::result::Result<String, String> {
    safe_path(path)?;

    let directory_flags = rustix::fs::OFlags::RDONLY
        | rustix::fs::OFlags::DIRECTORY
        | rustix::fs::OFlags::NOFOLLOW
        | rustix::fs::OFlags::CLOEXEC;
    let mut directory = rustix::fs::open(root, directory_flags, rustix::fs::Mode::empty())
        .map_err(|error| error.to_string())?;
    let mut pieces = path.split('/').peekable();
    while let Some(piece) = pieces.next() {
        if pieces.peek().is_some() {
            directory = rustix::fs::openat(
                &directory,
                piece,
                directory_flags,
                rustix::fs::Mode::empty(),
            )
            .map_err(|error| error.to_string())?;
        } else {
            let descriptor = rustix::fs::openat(
                &directory,
                piece,
                rustix::fs::OFlags::RDONLY
                    | rustix::fs::OFlags::NOFOLLOW
                    | rustix::fs::OFlags::CLOEXEC
                    | rustix::fs::OFlags::NONBLOCK,
                rustix::fs::Mode::empty(),
            )
            .map_err(|error| error.to_string())?;
            let file = std::fs::File::from(descriptor);
            let metadata = file.metadata().map_err(|error| error.to_string())?;
            if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES as u64 {
                return Err("declared context is not a bounded regular file".to_owned());
            }
            use std::io::Read;
            let mut text = String::new();
            file.take((MAX_FILE_BYTES + 1) as u64)
                .read_to_string(&mut text)
                .map_err(|error| error.to_string())?;
            if text.len() > MAX_FILE_BYTES || text.contains('\0') {
                return Err("context text bound/encoding refused".to_owned());
            }
            return Ok(text);
        }
    }
    Err("missing declared file name".to_owned())
}

#[cfg(not(unix))]
fn read_local(_root: &std::path::Path, _path: &str) -> std::result::Result<String, String> {
    Err("capability-root local context reads unavailable on this platform".to_owned())
}

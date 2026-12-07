//! Installed plugins, one sandboxed call, and what a call leaves for the reader.
//!
//! Plugins live in `<configuration directory>/plugins/<name>/`: a
//! `manifest.json` beside a `plugin.wasm` core WebAssembly module, with the
//! directory named as the manifest names the plugin. A call runs the module in
//! wasmi on a thread of its own, with fuel and memory limits, and the module
//! reaches the host only through three imports from the `mneme` module:
//!
//! - `input(ptr, cap) -> len` copies up to `cap` bytes of the call's JSON
//!   request to `ptr` and returns the request's whole length, while the
//!   window still holds the index the request was made from (see [`Lease`]);
//!   otherwise it returns -1 and copies nothing;
//! - `output(ptr, len) -> 0` hands back the JSON answer;
//! - `read_note(name_ptr, name_len, out_ptr, out_cap) -> len` copies up to
//!   `out_cap` bytes of one committed note's source, written as a JSON
//!   string, and returns its whole length, when the plugin is granted
//!   `notes.read`, the window still holds the index the call was handed
//!   (see [`Lease`]) and the name resolves to exactly one note of it.
//!   Otherwise it returns -1 and copies nothing, so a plugin cannot tell a
//!   missing note from one it may not read.
//!
//! The module exports its `memory` and `mneme_run: () -> i32`, which returns 0
//! after calling `output` once. There is no other import, so a plugin has no
//! file, network or clock access. Nothing a call returns is written: edits wait
//! in the vault's settings for the reader, and created notes wait for the
//! reader to confirm them.

/// The file that describes a plugin.
pub const MANIFEST_FILE: &str = "manifest.json";
/// The file that holds a plugin's module.
pub const MODULE_FILE: &str = "plugin.wasm";
/// The settings section that keeps each plugin's grant in one vault.
pub const GRANTS_SECTION: &str = "plugins";
/// The settings section that keeps the edits waiting in the Inbox.
pub const PENDING_SECTION: &str = "plugin-edits";
/// Edits that wait in the Inbox at most.
pub const PENDING_LIMIT: usize = 32;
/// The export a module runs.
pub const ENTRY: &str = "mneme_run";
/// The module a plugin imports the host from.
pub const HOST_MODULE: &str = "mneme";

const MANIFEST_BYTE_LIMIT: u64 = 65_536;
const MODULE_BYTE_LIMIT: u64 = 16 * 1024 * 1024;
const INSTALLED_LIMIT: usize = 64;
const ANSWER_BYTE_LIMIT: usize = 4 * 1024 * 1024;
const STACK_BYTES: usize = 8 * 1024 * 1024;
/// Bytes of a note's source `read_note` copies at most; a larger note reads
/// as refused, so one call cannot make the host serialize a huge note.
const READ_BYTE_LIMIT: usize = 4 * 1024 * 1024;
const REFUSED: i32 = -1;
const IMPORTS: [&str; 3] = ["input", "output", "read_note"];

/// The limits of one call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Units of fuel; one unit is about one WebAssembly instruction.
    pub fuel: u64,
    /// Bytes of linear memory the module may hold.
    pub memory_bytes: usize,
}

impl Limits {
    /// The window's limits: about a tenth of a second of work in a release
    /// build, and 32 MiB of memory.
    pub const WINDOW: Limits = Limits {
        fuel: 100_000_000,
        memory_bytes: 32 * 1024 * 1024,
    };
}

/// One installed plugin.
#[derive(Clone, Debug)]
pub struct Installed {
    pub manifest: mneme_notes::vault::plugins::Manifest,
    /// Hex digest of the manifest's and the module's bytes.
    pub digest: String,
    module: std::sync::Arc<[u8]>,
}

/// A plugin directory that could not be loaded, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unloaded {
    pub directory: String,
    pub reason: String,
}

/// The plugins one directory holds.
#[derive(Clone, Debug, Default)]
pub struct Shelf {
    pub installed: Vec<Installed>,
    pub unloaded: Vec<Unloaded>,
}

impl Shelf {
    /// The installed plugin named `name`.
    pub fn find(&self, name: &str) -> Option<&Installed> {
        self.installed
            .iter()
            .find(|installed| installed.manifest.name == name)
    }
}

/// The plugins directory under the configuration directory `settings`.
pub fn directory(settings: &std::path::Path) -> std::path::PathBuf {
    settings.join("plugins")
}

/// Load every plugin directory under `directory`, in name order. A missing
/// directory holds no plugins.
pub fn discover(directory: &std::path::Path) -> Shelf {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Shelf::default();
    };
    let mut paths: Vec<std::path::PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .take(INSTALLED_LIMIT)
        .collect();
    paths.sort();
    let mut shelf = Shelf {
        installed: Vec::with_capacity(paths.len()),
        unloaded: Vec::with_capacity(paths.len()),
    };
    for path in paths {
        let label = path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        match load(&path) {
            Ok(installed) => shelf.installed.push(installed),
            Err(reason) => shelf.unloaded.push(Unloaded {
                directory: label,
                reason,
            }),
        }
    }
    shelf
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestFile {
    format: String,
    name: String,
    title: String,
    version: String,
    abi: u32,
    capabilities: Vec<String>,
    commands: Option<Vec<CommandEntry>>,
    importer: Option<String>,
    layout: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CommandEntry {
    id: String,
    title: String,
}

/// Load the plugin in `directory`: its checked manifest, its module checked
/// for the host interface, and the digest that grants are tied to.
pub fn load(directory: &std::path::Path) -> Result<Installed, String> {
    let manifest_bytes = read_bounded(&directory.join(MANIFEST_FILE), MANIFEST_BYTE_LIMIT)?;
    let file: ManifestFile = serde_json::from_slice(&manifest_bytes)
        .map_err(|error| format!("{MANIFEST_FILE}: {error}"))?;
    if file.format != "mneme.plugin" {
        return Err(format!("{MANIFEST_FILE} is not a Mneme plugin manifest"));
    }
    let manifest = mneme_notes::vault::plugins::check(mneme_notes::vault::plugins::Declared {
        name: file.name,
        title: file.title,
        version: file.version,
        abi: file.abi,
        capabilities: file.capabilities,
        commands: file
            .commands
            .into_iter()
            .flatten()
            .map(|command| (command.id, command.title))
            .collect(),
        importer: file.importer,
        layout: file.layout,
    })?;
    if directory.file_name().and_then(std::ffi::OsStr::to_str) != Some(manifest.name.as_str()) {
        return Err(format!(
            "the directory must be named {}, as its manifest names the plugin",
            manifest.name
        ));
    }
    let module = read_bounded(&directory.join(MODULE_FILE), MODULE_BYTE_LIMIT)?;
    check_module(&module)?;
    let mut digested = Vec::with_capacity(manifest_bytes.len().saturating_add(module.len()));
    digested.extend_from_slice(&manifest_bytes);
    digested.extend_from_slice(&module);
    Ok(Installed {
        manifest,
        digest: mneme_core::ContentDigest::of_source_bytes(&digested).to_hex(),
        module: std::sync::Arc::from(module),
    })
}

/// Read the regular file at `path`, refusing one larger than `limit` bytes.
/// Anything but a regular file is refused before it is opened, so a pipe
/// cannot block the read, and the read stops one byte past the limit, so a
/// file that grows meanwhile cannot exceed it.
pub fn read_bounded(path: &std::path::Path, limit: u64) -> Result<Vec<u8>, String> {
    let name = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let metadata = std::fs::metadata(path).map_err(|error| format!("{name}: {error}"))?;
    if !metadata.is_file() {
        return Err(format!("{name} is not a regular file"));
    }
    let file = std::fs::File::open(path).map_err(|error| format!("{name}: {error}"))?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(file, limit.saturating_add(1)),
        &mut bytes,
    )
    .map_err(|error| format!("{name}: {error}"))?;
    let read = u64::try_from(bytes.len()).map_err(|error| format!("{name}: {error}"))?;
    if read > limit {
        return Err(format!("{name} is larger than {limit} bytes"));
    }
    Ok(bytes)
}

/// Check that `module` validates and imports only the host interface, and
/// exports its memory and its entry point.
fn check_module(module: &[u8]) -> Result<(), String> {
    let engine = wasmi::Engine::new(&config());
    let parsed =
        wasmi::Module::new(&engine, module).map_err(|error| format!("{MODULE_FILE}: {error}"))?;
    if let Some(import) = parsed
        .imports()
        .find(|import| import.module() != HOST_MODULE || !IMPORTS.contains(&import.name()))
    {
        return Err(format!(
            "{MODULE_FILE} imports {}.{}, which the host does not offer",
            import.module(),
            import.name()
        ));
    }
    let has_memory = parsed.exports().any(|export| {
        export.name() == "memory" && matches!(export.ty(), wasmi::ExternType::Memory(_))
    });
    let has_entry = parsed
        .exports()
        .any(|export| export.name() == ENTRY && matches!(export.ty(), wasmi::ExternType::Func(_)));
    if has_memory && has_entry {
        Ok(())
    } else {
        Err(format!("{MODULE_FILE} must export memory and {ENTRY}"))
    }
}

#[allow(unknown_lints, explicit_defaults)] // wasmi::Config has no other constructor
fn config() -> wasmi::Config {
    let mut config = wasmi::Config::default();
    config.consume_fuel(true);
    config
}

/// Why a call ended without an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The plugin does not run here, or not for this call.
    NotGranted(String),
    /// It used all its fuel.
    Fuel,
    /// It asked for more memory than its limit.
    Memory,
    /// It trapped or could not start.
    Trap(String),
    /// It finished without an answer.
    Silent(String),
    /// Its answer is not a valid answer to the call.
    Malformed(String),
}

impl std::fmt::Display for Stop {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Stop::NotGranted(reason) => write!(formatter, "it does not run: {reason}"),
            Stop::Fuel => formatter.write_str("it was stopped: it used all its fuel"),
            Stop::Memory => formatter.write_str("it was stopped: it exceeded its memory limit"),
            Stop::Trap(reason) => write!(formatter, "it failed: {reason}"),
            Stop::Silent(reason) => write!(formatter, "it gave no answer: {reason}"),
            Stop::Malformed(reason) => write!(formatter, "its answer was refused: {reason}"),
        }
    }
}

/// What the host holds for one call.
struct Host {
    limits: wasmi::StoreLimits,
    input: Vec<u8>,
    output: Option<Vec<u8>>,
    index: Option<std::sync::Arc<mneme_notes::vault::NoteIndex>>,
    lease: Lease,
}

/// The window's hold on the note index a call was handed.
///
/// The window counts every note index it drops because the workspace
/// withheld it or its view was superseded. A call records the count when it
/// is dispatched, and `input` and `read_note` copy what the index holds into
/// the plugin only while the count is still that one. Each copy holds the
/// count's read lock until the guest's memory is written, and dropping the
/// index takes its write lock, so the drop waits for a copy in flight and no
/// copy starts after it. A count that cannot be read holds nothing. The
/// default lease is never revoked.
#[derive(Clone, Debug)]
pub struct Lease {
    drops: std::sync::Arc<std::sync::RwLock<u64>>,
    /// The count at dispatch, or `None` when it could not be read.
    at: Option<u64>,
}

impl Default for Lease {
    fn default() -> Lease {
        Lease {
            drops: std::sync::Arc::default(),
            at: Some(0),
        }
    }
}

impl Lease {
    /// A lease on the index the window holds now, revoked by the next drop
    /// `drops` counts.
    pub fn of(drops: &std::sync::Arc<std::sync::RwLock<u64>>) -> Lease {
        Lease {
            drops: std::sync::Arc::clone(drops),
            at: drops.read().ok().map(|count| *count),
        }
    }

    /// Count one more drop of the window's index, revoking every lease taken
    /// before it. It waits for every copy from the index into a plugin that
    /// is in flight, and no such copy starts once it returns. A poisoned
    /// count is still counted.
    pub fn revoke_all(drops: &std::sync::RwLock<u64>) {
        let mut count = drops
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *count = count.wrapping_add(1);
    }

    /// Whether the window still holds the index this lease was taken on.
    pub fn is_held(&self) -> bool {
        self.hold().is_some()
    }

    /// Hold off revocation while the window still holds the index: the
    /// index is not dropped until the guard is. `None` once it is dropped,
    /// or when the count cannot be read.
    fn hold(&self) -> Option<std::sync::RwLockReadGuard<'_, u64>> {
        let count = self.drops.read().ok()?;
        (Some(*count) == self.at).then_some(count)
    }
}

/// One call to a plugin.
#[derive(Clone, Debug)]
pub struct Request {
    /// What the window asks of the plugin.
    pub call: mneme_notes::vault::plugins::Call,
    /// The JSON request the plugin reads with `input`.
    pub input: String,
    /// What `read_note` may read; withheld unless the plugin is granted
    /// `notes.read`.
    pub index: Option<std::sync::Arc<mneme_notes::vault::NoteIndex>>,
    /// How long `read_note` may read `index`.
    pub lease: Lease,
    pub limits: Limits,
}

/// Run `request` on `installed` as it stands, and check its answer.
pub fn run(
    installed: &Installed,
    standing: &mneme_notes::vault::plugins::Standing,
    request: Request,
) -> Result<mneme_notes::vault::plugins::Answer, Stop> {
    let Request {
        call,
        input,
        index,
        lease,
        limits,
    } = request;
    match standing {
        mneme_notes::vault::plugins::Standing::Ungranted => {
            return Err(Stop::NotGranted("the reader has not granted it".to_owned()));
        }
        mneme_notes::vault::plugins::Standing::Changed => {
            return Err(Stop::NotGranted(
                "its code changed since it was granted".to_owned(),
            ));
        }
        mneme_notes::vault::plugins::Standing::Granted(_) => {}
    }
    if !standing.is_allowed(call.capability()) {
        return Err(Stop::NotGranted(format!(
            "it is not granted {}",
            call.capability().name()
        )));
    }
    let readable =
        index.filter(|_| standing.is_allowed(mneme_notes::vault::plugins::Capability::NotesRead));
    let module = std::sync::Arc::clone(&installed.module);
    let host = Host {
        limits: wasmi::StoreLimitsBuilder::new()
            .memory_size(limits.memory_bytes)
            .memories(1)
            .instances(1)
            .tables(1)
            .table_elements(10_000)
            .trap_on_grow_failure(true)
            .build(),
        input: input.into_bytes(),
        output: None,
        index: readable,
        lease,
    };
    let output = std::thread::Builder::new()
        .name("mneme-plugin".to_owned())
        .stack_size(STACK_BYTES)
        .spawn(move || execute(&module, host, limits.fuel))
        .map_err(|error| Stop::Trap(format!("its thread could not start: {error}")))?
        .join()
        .map_err(|_| Stop::Trap("its thread failed".to_owned()))??;
    let reply = reply(&output)?;
    mneme_notes::vault::plugins::answer(call, standing, reply).map_err(Stop::Malformed)
}

fn execute(module: &[u8], host: Host, fuel: u64) -> Result<Vec<u8>, Stop> {
    let engine = wasmi::Engine::new(&config());
    let parsed =
        wasmi::Module::new(&engine, module).map_err(|error| Stop::Trap(error.to_string()))?;
    let mut store = wasmi::Store::new(&engine, host);
    store.limiter(|host| &mut host.limits);
    store
        .set_fuel(fuel)
        .map_err(|error| Stop::Trap(error.to_string()))?;
    let linker = linker(&engine).map_err(|error| Stop::Trap(error.to_string()))?;
    let instance = linker
        .instantiate_and_start(&mut store, &parsed)
        .map_err(|error| stopped(&error))?;
    let entry = instance
        .get_typed_func::<(), i32>(&store, ENTRY)
        .map_err(|error| Stop::Trap(error.to_string()))?;
    let code = entry
        .call(&mut store, ())
        .map_err(|error| stopped(&error))?;
    if code != 0 {
        return Err(Stop::Silent(format!("{ENTRY} returned {code}")));
    }
    store
        .into_data()
        .output
        .ok_or_else(|| Stop::Silent("it never called output".to_owned()))
}

fn stopped(error: &wasmi::Error) -> Stop {
    match error.as_trap_code() {
        Some(wasmi::TrapCode::OutOfFuel) => Stop::Fuel,
        Some(wasmi::TrapCode::GrowthOperationLimited) => Stop::Memory,
        Some(_) | None if error.to_string().contains("resource limiter") => Stop::Memory,
        Some(_) | None => Stop::Trap(error.to_string()),
    }
}

fn linker(engine: &wasmi::Engine) -> Result<wasmi::Linker<Host>, wasmi::Error> {
    let mut linker = wasmi::Linker::<Host>::new(engine);
    linker.func_wrap(HOST_MODULE, "input", host_input)?;
    linker.func_wrap(HOST_MODULE, "output", host_output)?;
    linker.func_wrap(HOST_MODULE, "read_note", host_read_note)?;
    Ok(linker)
}

fn guest_memory(caller: &wasmi::Caller<'_, Host>) -> Option<wasmi::Memory> {
    caller
        .get_export("memory")
        .and_then(wasmi::Extern::into_memory)
}

/// Copy up to `cap` bytes of `bytes` to `ptr` in the guest's memory and
/// return the whole length, or `REFUSED` when the range is not the guest's.
fn copy_out(caller: &mut wasmi::Caller<'_, Host>, bytes: &[u8], ptr: i32, cap: i32) -> i32 {
    let (Some(memory), Ok(offset), Ok(capacity), Ok(length)) = (
        guest_memory(caller),
        usize::try_from(ptr),
        usize::try_from(cap),
        i32::try_from(bytes.len()),
    ) else {
        return REFUSED;
    };
    let taken = bytes.get(..capacity.min(bytes.len())).unwrap_or_default();
    match memory.write(caller, offset, taken) {
        Ok(()) => length,
        Err(_) => REFUSED,
    }
}

/// Read `len` bytes at `ptr` from the guest's memory.
fn copy_in(caller: &wasmi::Caller<'_, Host>, ptr: i32, len: i32, limit: usize) -> Option<Vec<u8>> {
    let memory = guest_memory(caller)?;
    let offset = usize::try_from(ptr).ok()?;
    let length = usize::try_from(len)
        .ok()
        .filter(|length| *length <= limit)?;
    let mut bytes = vec![0; length];
    memory.read(caller, offset, &mut bytes).ok()?;
    Some(bytes)
}

/// Copy the call's request to the guest. A command's or layout's request
/// quotes the note index, so it is copied only under the call's lease, held
/// until the copy is written.
fn host_input(mut caller: wasmi::Caller<'_, Host>, ptr: i32, cap: i32) -> i32 {
    let lease = caller.data().lease.clone();
    let Some(_held) = lease.hold() else {
        return REFUSED;
    };
    let input = std::mem::take(&mut caller.data_mut().input);
    let length = copy_out(&mut caller, &input, ptr, cap);
    caller.data_mut().input = input;
    length
}

fn host_output(mut caller: wasmi::Caller<'_, Host>, ptr: i32, len: i32) -> i32 {
    if caller.data().output.is_some() {
        return REFUSED;
    }
    match copy_in(&caller, ptr, len, ANSWER_BYTE_LIMIT) {
        Some(bytes) => {
            caller.data_mut().output = Some(bytes);
            0
        }
        None => REFUSED,
    }
}

fn host_read_note(
    mut caller: wasmi::Caller<'_, Host>,
    name_ptr: i32,
    name_len: i32,
    out_ptr: i32,
    out_cap: i32,
) -> i32 {
    let Some(index) = caller.data().index.clone() else {
        return REFUSED;
    };
    let Some(name) = copy_in(
        &caller,
        name_ptr,
        name_len,
        mneme_notes::vault::plugins::TITLE_LIMIT.saturating_mul(4),
    )
    .and_then(|bytes| String::from_utf8(bytes).ok()) else {
        return REFUSED;
    };
    let Some(source) = index
        .resolve(&name)
        .document()
        .and_then(|document| index.source(document))
        .filter(|source| source.len() <= READ_BYTE_LIMIT)
    else {
        return REFUSED;
    };
    // The window may have dropped the index since the call was dispatched;
    // no note text it held reaches the plugin after that, and the drop
    // waits until this copy is written.
    let lease = caller.data().lease.clone();
    let Some(_held) = lease.hold() else {
        caller.data_mut().index = None;
        return REFUSED;
    };
    match serde_json::to_vec(source) {
        Ok(literal) => copy_out(&mut caller, &literal, out_ptr, out_cap),
        Err(_) => REFUSED,
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct AnswerFile {
    message: Option<String>,
    edits: Option<Vec<EditEntry>>,
    markdown: Option<String>,
    notes: Option<Vec<CreatedEntry>>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct EditEntry {
    note: String,
    text: String,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CreatedEntry {
    path: String,
    title: String,
    text: String,
}

fn reply(output: &[u8]) -> Result<mneme_notes::vault::plugins::Reply, Stop> {
    let file: AnswerFile = serde_json::from_slice(output)
        .map_err(|error| Stop::Malformed(format!("it is not an answer: {error}")))?;
    Ok(mneme_notes::vault::plugins::Reply {
        message: file.message,
        edits: file
            .edits
            .into_iter()
            .flatten()
            .map(|edit| (edit.note, edit.text))
            .collect(),
        markdown: file.markdown,
        created: file
            .notes
            .into_iter()
            .flatten()
            .map(|note| (note.path, note.title, note.text))
            .collect(),
    })
}

/// The request for running the palette command `command`, naming the open
/// note when there is one and the plugin may read it.
pub fn command_input(command: &str, note: Option<&str>) -> String {
    serde_json::json!({ "call": "command", "command": command, "note": note }).to_string()
}

/// The request for laying out the rows `shown` of a view.
pub fn layout_input(shown: &mneme_notes::listing::query::Shown) -> String {
    let rows: Vec<serde_json::Value> = shown
        .rows
        .iter()
        .map(|row| {
            serde_json::json!({
                "title": row.note.title,
                "path": row.note.path,
                "cells": row.cells,
            })
        })
        .collect();
    serde_json::json!({
        "call": "layout",
        "columns": shown.columns,
        "rows": rows,
        "total": shown.total,
    })
    .to_string()
}

/// The request for converting the picked files, each a file name and its text.
pub fn import_input(files: &[(String, String)]) -> String {
    let files: Vec<serde_json::Value> = files
        .iter()
        .map(|(name, text)| serde_json::json!({ "name": name, "text": text }))
        .collect();
    serde_json::json!({ "call": "import", "files": files }).to_string()
}

/// A grant as the vault's settings keep it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct GrantEntry {
    digest: String,
    capabilities: Vec<String>,
}

/// The grants the vault's settings keep, by plugin name. Capabilities this
/// build does not know are dropped.
pub fn grants(
    store: &crate::notes::prefs::Store,
) -> std::collections::BTreeMap<String, mneme_notes::vault::plugins::Grant> {
    store
        .section::<std::collections::BTreeMap<String, GrantEntry>>(GRANTS_SECTION)
        .unwrap_or_default()
        .into_iter()
        .map(|(name, entry)| {
            let capabilities = entry
                .capabilities
                .iter()
                .filter_map(|capability| mneme_notes::vault::plugins::Capability::parse(capability))
                .collect();
            (
                name,
                mneme_notes::vault::plugins::Grant {
                    digest: entry.digest,
                    capabilities,
                },
            )
        })
        .collect()
}

/// Keep `grant` for the plugin `name`, or remove its grant when `None`.
pub fn keep_grant(
    store: &mut crate::notes::prefs::Store,
    name: &str,
    grant: Option<&mneme_notes::vault::plugins::Grant>,
) -> Result<(), String> {
    let mut entries = store
        .section::<std::collections::BTreeMap<String, GrantEntry>>(GRANTS_SECTION)
        .unwrap_or_default();
    match grant {
        Some(grant) => {
            entries.insert(
                name.to_owned(),
                GrantEntry {
                    digest: grant.digest.clone(),
                    capabilities: grant
                        .capabilities
                        .iter()
                        .map(|capability| capability.name().to_owned())
                        .collect(),
                },
            );
        }
        None => {
            entries.remove(name);
        }
    }
    store.put(GRANTS_SECTION, &entries)
}

/// A note edit a plugin proposed, waiting in the Inbox for the reader.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposed {
    /// The proposing plugin's name, title and digest when it proposed.
    pub plugin: String,
    pub plugin_title: String,
    pub digest: String,
    /// The note, by hex record id, with its title and path when proposed.
    pub document: String,
    pub title: String,
    pub path: String,
    /// Hex digest of the committed source the edit replaces.
    pub base: String,
    /// The note's whole proposed text.
    pub text: String,
}

/// The edits the vault's settings keep waiting.
pub fn pending(store: &crate::notes::prefs::Store) -> Vec<Proposed> {
    store
        .section::<Vec<Proposed>>(PENDING_SECTION)
        .unwrap_or_default()
}

/// Keep `pending` as the edits waiting in the Inbox.
pub fn keep_pending(
    store: &mut crate::notes::prefs::Store,
    pending: &[Proposed],
) -> Result<(), String> {
    if pending.len() > PENDING_LIMIT {
        return Err(format!(
            "the Inbox holds at most {PENDING_LIMIT} plugin edits; decide some first"
        ));
    }
    store.put(PENDING_SECTION, &pending)
}

/// The proposals `edits` make against the committed notes of `index`. Every
/// edit must name exactly one note whose source the index holds.
pub fn proposals(
    installed: &Installed,
    edits: &[mneme_notes::vault::plugins::Edit],
    index: &mneme_notes::vault::NoteIndex,
) -> Result<Vec<Proposed>, String> {
    edits
        .iter()
        .map(|edit| {
            let summary = index
                .resolve(&edit.note)
                .document()
                .and_then(|document| index.note(document))
                .ok_or_else(|| {
                    format!(
                        "it proposes an edit to {:?}, which names no single note",
                        edit.note
                    )
                })?;
            let source = index
                .source(summary.document)
                .ok_or_else(|| format!("the source of {} is not indexed", summary.title))?;
            Ok(Proposed {
                plugin: installed.manifest.name.clone(),
                plugin_title: installed.manifest.title.clone(),
                digest: installed.digest.clone(),
                document: summary.document.to_hex(),
                title: summary.title.clone(),
                path: summary.path.clone(),
                base: mneme_core::ContentDigest::of_source_bytes(source.as_bytes()).to_hex(),
                text: edit.text.clone(),
            })
        })
        .collect()
}

impl crate::notes::Vault {
    /// Commit a waiting plugin edit as the reader's own save, when the note
    /// has no draft and still holds the source the edit was proposed against.
    pub fn accept_proposed(&self, proposed: &Proposed) -> Result<String, crate::model::UiError> {
        let document = mneme_core::RecordId::from_hex(&proposed.document).map_err(|error| {
            crate::model::UiError::State(format!("the proposed edit names no note: {error}"))
        })?;
        let mut controller = self.open_note(document)?;
        crate::notes::ensure_no_note_draft(
            &controller,
            "save or discard it before accepting this edit",
        )?;
        let current =
            mneme_core::ContentDigest::of_source_bytes(controller.state().source.as_bytes())
                .to_hex();
        if current != proposed.base {
            return Err(crate::model::UiError::Conflict(format!(
                "\"{}\" changed after {} proposed this edit; reject it and run the plugin again",
                proposed.title, proposed.plugin_title
            )));
        }
        controller.set_draft(proposed.text.clone())?;
        controller.save_draft()?;
        Ok(format!(
            "accepted the edit {} proposed to \"{}\"",
            proposed.plugin_title, proposed.title
        ))
    }

    /// Commit the notes a plugin import created, which the reader confirmed,
    /// and return the paths committed and the failures by path.
    pub fn commit_created(
        &self,
        created: &[mneme_notes::vault::plugins::Created],
    ) -> (Vec<String>, Vec<(String, String)>) {
        let mut committed = Vec::with_capacity(created.len());
        let mut failed = Vec::with_capacity(created.len());
        for note in created
            .iter()
            .take(mneme_notes::vault::plugins::CREATED_LIMIT)
        {
            match self.commit_source(crate::notes::creation::SourceAtPath {
                title: &note.title,
                path: &note.path,
                text: &note.text,
            }) {
                Ok(_) => committed.push(note.path.clone()),
                Err(error) => failed.push((note.path.clone(), error.to_string())),
            }
        }
        (committed, failed)
    }
}

#[cfg(test)]
mod tests {
    const LOOPING: &str = r#"(module (memory (export "memory") 1)
      (func (export "mneme_run") (result i32) (loop $again (br $again)) (i32.const 0)))"#;
    const GROWING: &str = r#"(module (memory (export "memory") 1)
      (func (export "mneme_run") (result i32)
        (loop $again (drop (memory.grow (i32.const 16))) (br $again)) (i32.const 0)))"#;
    const OVERSIZED: &str = r#"(module (memory (export "memory") 1024)
      (func (export "mneme_run") (result i32) (i32.const 0)))"#;
    const TRAPPING: &str = r#"(module (memory (export "memory") 1)
      (func (export "mneme_run") (result i32) unreachable))"#;
    const RECURSING: &str = r#"(module (memory (export "memory") 1)
      (func $deeper (call $deeper))
      (func (export "mneme_run") (result i32) (call $deeper) (i32.const 0)))"#;
    const WASI: &str = r#"(module
      (import "wasi_snapshot_preview1" "fd_write" (func (param i32 i32 i32 i32) (result i32)))
      (memory (export "memory") 1)
      (func (export "mneme_run") (result i32) (i32.const 0)))"#;
    /// Reads Garden; answers "refused" when the read is refused, and
    /// otherwise proposes Garden's source with one more line.
    const READER: &str = r#"(module
      (import "mneme" "read_note" (func $read (param i32 i32 i32 i32) (result i32)))
      (import "mneme" "output" (func $output (param i32 i32) (result i32)))
      (memory (export "memory") 1)
      (data (i32.const 0) "Garden")
      (data (i32.const 16) "{\"message\":\"refused\"}")
      (data (i32.const 64) "{\"edits\":[{\"note\":\"Garden\",\"text\":")
      (data (i32.const 8192) "\\n- added by a plugin\"}]}")
      (func (export "mneme_run") (result i32) (local $length i32)
        (local.set $length (call $read (i32.const 0) (i32.const 6) (i32.const 98) (i32.const 8000)))
        (if (i32.lt_s (local.get $length) (i32.const 0))
          (then (drop (call $output (i32.const 16) (i32.const 21))) (return (i32.const 0))))
        (memory.copy (i32.add (i32.const 97) (local.get $length)) (i32.const 8192) (i32.const 25))
        (drop (call $output (i32.const 64) (i32.add (i32.const 58) (local.get $length))))
        (i32.const 0)))"#;
    /// Lays out "read" when it is handed its request, and "refused" when
    /// `input` is refused.
    const LAYING_OUT: &str = r#"(module
      (import "mneme" "input" (func $input (param i32 i32) (result i32)))
      (import "mneme" "output" (func $output (param i32 i32) (result i32)))
      (memory (export "memory") 1)
      (data (i32.const 0) "{\"markdown\":\"refused\"}")
      (data (i32.const 32) "{\"markdown\":\"read\"}")
      (func (export "mneme_run") (result i32)
        (if (i32.lt_s (call $input (i32.const 1024) (i32.const 8192)) (i32.const 0))
          (then (drop (call $output (i32.const 0) (i32.const 22))) (return (i32.const 0))))
        (drop (call $output (i32.const 32) (i32.const 19)))
        (i32.const 0)))"#;

    const COMMANDING: &str = r#"["notes.read", "proposals.write", "palette.command"]"#;

    fn install(root: &std::path::Path, name: &str, wat: &str) -> std::path::PathBuf {
        let directory = root.join(name);
        std::fs::create_dir_all(&directory).expect("plugin directory");
        let manifest = format!(
            r#"{{"format": "mneme.plugin", "name": "{name}", "title": "Test {name}", "version": "1", "abi": 1,
                "capabilities": {COMMANDING}, "commands": [{{"id": "go", "title": "Go"}}]}}"#
        );
        std::fs::write(directory.join(super::MANIFEST_FILE), manifest).expect("manifest");
        std::fs::write(
            directory.join(super::MODULE_FILE),
            wat::parse_str(wat).expect("wat"),
        )
        .expect("module");
        directory
    }

    fn granted(
        capabilities: &[mneme_notes::vault::plugins::Capability],
    ) -> mneme_notes::vault::plugins::Standing {
        mneme_notes::vault::plugins::Standing::Granted(capabilities.to_vec())
    }

    fn index(notes: &[(&str, &str)]) -> std::sync::Arc<mneme_notes::vault::NoteIndex> {
        let notes = notes
            .iter()
            .zip(1_u8..)
            .map(|((title, source), id)| mneme_notes::ports::CatalogNote {
                document: mneme_core::RecordId::from_bytes([id; 16]),
                title: (*title).to_owned(),
                path: Some(format!("{title}.md")),
                text: mneme_notes::ports::NoteText::Text((*source).to_owned()),
                has_draft: false,
                recognized: Vec::new(),
            })
            .collect();
        std::sync::Arc::new(mneme_notes::vault::NoteIndex::build(
            mneme_notes::ports::Catalog {
                key: mneme_notes::ports::CatalogKey {
                    revision: mneme_core::WorkspaceRevisionId::from_bytes([9; 16]),
                    generation: 1,
                    scope: mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "default")
                        .expect("scope"),
                },
                notes,
            },
        ))
    }

    const SMALL: super::Limits = super::Limits {
        fuel: 1_000_000,
        memory_bytes: 1 << 20,
    };

    fn command(
        installed: &super::Installed,
        standing: &mneme_notes::vault::plugins::Standing,
        notes: Option<std::sync::Arc<mneme_notes::vault::NoteIndex>>,
    ) -> Result<mneme_notes::vault::plugins::Answer, super::Stop> {
        leased_command(installed, standing, notes, super::Lease::default())
    }

    fn leased_command(
        installed: &super::Installed,
        standing: &mneme_notes::vault::plugins::Standing,
        notes: Option<std::sync::Arc<mneme_notes::vault::NoteIndex>>,
        lease: super::Lease,
    ) -> Result<mneme_notes::vault::plugins::Answer, super::Stop> {
        super::run(
            installed,
            standing,
            super::Request {
                call: mneme_notes::vault::plugins::Call::Command,
                input: super::command_input("go", None),
                index: notes,
                lease,
                limits: SMALL,
            },
        )
    }

    #[test]
    fn a_looping_growing_or_trapping_plugin_is_stopped_and_reported() {
        let root = tempfile::tempdir().expect("plugins");
        let standing = granted(&[mneme_notes::vault::plugins::Capability::PaletteCommand]);
        let outcomes: Vec<Result<mneme_notes::vault::plugins::Answer, super::Stop>> = [
            ("looping", LOOPING),
            ("growing", GROWING),
            ("oversized", OVERSIZED),
            ("trapping", TRAPPING),
            ("recursing", RECURSING),
        ]
        .into_iter()
        .map(|(name, wat)| {
            let installed = super::load(&install(root.path(), name, wat)).expect("load");
            command(&installed, &standing, None)
        })
        .collect();
        assert_eq!(outcomes.first(), Some(&Err(super::Stop::Fuel)));
        assert_eq!(outcomes.get(1), Some(&Err(super::Stop::Memory)));
        assert_eq!(outcomes.get(2), Some(&Err(super::Stop::Memory)));
        assert!(
            matches!(outcomes.get(3), Some(Err(super::Stop::Trap(reason))) if reason.contains("unreachable")),
            "{outcomes:?}"
        );
        assert!(
            matches!(outcomes.get(4), Some(Err(super::Stop::Trap(reason))) if reason.contains("stack")),
            "unbounded recursion traps in the interpreter instead of overflowing the thread: {outcomes:?}"
        );
    }

    #[test]
    fn a_refused_read_cannot_tell_a_missing_note_from_a_hidden_one() {
        let root = tempfile::tempdir().expect("plugins");
        let installed = super::load(&install(root.path(), "reader", READER)).expect("load");
        let garden = index(&[("Garden", "# Garden\nTomatoes \"red\"")]);
        let commanding = granted(&[
            mneme_notes::vault::plugins::Capability::ProposalsWrite,
            mneme_notes::vault::plugins::Capability::PaletteCommand,
        ]);
        let hidden = command(
            &installed,
            &commanding,
            Some(std::sync::Arc::clone(&garden)),
        )
        .expect("answer");
        let reading = granted(&[
            mneme_notes::vault::plugins::Capability::NotesRead,
            mneme_notes::vault::plugins::Capability::ProposalsWrite,
            mneme_notes::vault::plugins::Capability::PaletteCommand,
        ]);
        let missing =
            command(&installed, &reading, Some(index(&[("Shed", "tools")]))).expect("answer");
        assert_eq!(hidden.message.as_deref(), Some("refused"));
        assert_eq!(hidden, missing, "both refusals look the same to the plugin");
        let read =
            command(&installed, &reading, Some(std::sync::Arc::clone(&garden))).expect("answer");
        let proposed = super::proposals(&installed, &read.edits, &garden).expect("proposals");
        assert_eq!(
            proposed
                .iter()
                .map(|edit| edit.text.as_str())
                .collect::<Vec<_>>(),
            vec!["# Garden\nTomatoes \"red\"\n- added by a plugin"]
        );
        assert_eq!(
            proposed.first().map(|edit| edit.title.as_str()),
            Some("Garden")
        );
    }

    #[test]
    fn a_call_reads_no_note_once_the_window_drops_its_index() {
        let root = tempfile::tempdir().expect("plugins");
        let installed = super::load(&install(root.path(), "reader", READER)).expect("load");
        let garden = index(&[("Garden", "# Garden\nTomatoes")]);
        let reading = granted(&[
            mneme_notes::vault::plugins::Capability::NotesRead,
            mneme_notes::vault::plugins::Capability::ProposalsWrite,
            mneme_notes::vault::plugins::Capability::PaletteCommand,
        ]);
        let drops = std::sync::Arc::new(std::sync::RwLock::new(0));
        let held = leased_command(
            &installed,
            &reading,
            Some(std::sync::Arc::clone(&garden)),
            super::Lease::of(&drops),
        )
        .expect("answer");
        assert_eq!(held.edits.len(), 1, "a held lease reads the note");
        // Dispatched before the drop, run after it: the read is refused.
        let lease = super::Lease::of(&drops);
        super::Lease::revoke_all(&drops);
        let revoked = leased_command(&installed, &reading, Some(garden), lease).expect("answer");
        assert_eq!(revoked.message.as_deref(), Some("refused"));
        assert!(revoked.edits.is_empty());
    }

    #[test]
    fn a_layout_is_not_handed_its_rows_once_the_window_drops_its_index() {
        let root = tempfile::tempdir().expect("plugins");
        let installed = super::load(&install(root.path(), "layout", LAYING_OUT)).expect("load");
        let standing = granted(&[mneme_notes::vault::plugins::Capability::ViewLayout]);
        let shown = mneme_notes::listing::query::Shown {
            columns: vec!["Garden".to_owned()],
            rows: Vec::new(),
            lanes: Vec::new(),
            tasks: Vec::new(),
            total: 0,
            incomplete: None,
            calendar: Vec::new(),
        };
        let drops = std::sync::Arc::new(std::sync::RwLock::new(0));
        let lay_out = |lease| {
            super::run(
                &installed,
                &standing,
                super::Request {
                    call: mneme_notes::vault::plugins::Call::Layout,
                    input: super::layout_input(&shown),
                    index: None,
                    lease,
                    limits: SMALL,
                },
            )
            .expect("answer")
        };
        let held = lay_out(super::Lease::of(&drops));
        assert_eq!(held.markdown.as_deref(), Some("read"));
        let lease = super::Lease::of(&drops);
        super::Lease::revoke_all(&drops);
        assert_eq!(lay_out(lease).markdown.as_deref(), Some("refused"));
    }

    #[test]
    fn revoking_waits_for_a_copy_in_flight_and_no_copy_follows_it() {
        let drops = std::sync::Arc::new(std::sync::RwLock::new(0));
        let lease = super::Lease::of(&drops);
        let copying = lease.hold().expect("a fresh lease holds");
        let (done, revoked) = std::sync::mpsc::sync_channel(1);
        let revoking = {
            let drops = std::sync::Arc::clone(&drops);
            std::thread::spawn(move || {
                super::Lease::revoke_all(&drops);
                done.send(()).expect("report");
            })
        };
        assert!(
            revoked
                .recv_timeout(std::time::Duration::from_millis(200))
                .is_err(),
            "revoking waits while a copy holds the lease"
        );
        drop(copying);
        revoked
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("revoking finishes once the copy is written");
        revoking.join().expect("revoking thread");
        assert!(lease.hold().is_none(), "no copy starts after revocation");
    }

    #[test]
    fn a_poisoned_count_holds_no_lease_and_still_revokes() {
        let drops = std::sync::Arc::new(std::sync::RwLock::new(0_u64));
        let before = super::Lease::of(&drops);
        let poisoning = std::sync::Arc::clone(&drops);
        let poisoned = std::thread::spawn(move || {
            let _count = poisoning.write();
            // Unwinding while the write lock is held poisons it.
            std::panic::resume_unwind(Box::new("poison the count"))
        })
        .join();
        assert!(poisoned.is_err(), "the poisoning thread unwound");
        assert!(drops.is_poisoned());
        super::Lease::revoke_all(&drops);
        assert!(!before.is_held());
        assert!(!super::Lease::of(&drops).is_held());
        assert_eq!(
            *drops
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            1
        );
    }

    #[test]
    fn changed_code_does_not_run_on_its_old_grant() {
        let root = tempfile::tempdir().expect("plugins");
        let directory = install(root.path(), "reader", READER);
        let first = super::load(&directory).expect("load");
        let kept = mneme_notes::vault::plugins::grant(
            &first.manifest,
            &first.digest,
            &[mneme_notes::vault::plugins::Capability::PaletteCommand],
        )
        .expect("grant");
        std::fs::write(
            directory.join(super::MODULE_FILE),
            wat::parse_str(TRAPPING).expect("wat"),
        )
        .expect("replace module");
        let changed = super::load(&directory).expect("reload");
        let standing =
            mneme_notes::vault::plugins::standing(&changed.manifest, &changed.digest, Some(&kept));
        assert_eq!(standing, mneme_notes::vault::plugins::Standing::Changed);
        assert!(matches!(
            command(&changed, &standing, None),
            Err(super::Stop::NotGranted(_))
        ));
    }

    #[test]
    fn a_module_that_imports_anything_but_the_host_is_not_loaded() {
        let root = tempfile::tempdir().expect("plugins");
        let error = super::load(&install(root.path(), "wasi", WASI)).expect_err("refused");
        assert!(error.contains("wasi_snapshot_preview1.fd_write"), "{error}");
        let shelf = super::discover(root.path());
        assert!(shelf.installed.is_empty());
        assert_eq!(
            shelf
                .unloaded
                .first()
                .map(|unloaded| unloaded.directory.as_str()),
            Some("wasi")
        );
    }
}

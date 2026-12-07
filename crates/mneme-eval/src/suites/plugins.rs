//! Acceptance suite for the plugin host: limits stop a plugin, a refused read
//! learns nothing, edits wait for the reader, changed code asks again, a
//! layout returns Markdown and an import waits for confirmation. The plugins
//! are WebAssembly text compiled here; the cases run them through the same
//! loader and sandbox the window uses.

use serde::Deserialize;

/// Fuel and memory small enough that a looping plugin stops quickly.
const LIMITS: mneme_desktop::notes::workers::plugins::Limits =
    mneme_desktop::notes::workers::plugins::Limits {
        fuel: 1_000_000,
        memory_bytes: 1 << 20,
    };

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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Note {
    title: String,
    path: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReadExpectation {
    notes: Vec<Note>,
    reads: String,
    missing: String,
    /// What the plugin answers when its read is refused.
    refused: String,
    /// The text it proposes once it may read the note.
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LimitExpectation {
    /// How the looping, growing, oversized, trapping and endlessly recursing
    /// plugins stop.
    stops: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EditExpectation {
    notes: Vec<Note>,
    reads: String,
    text: String,
    /// What accepting an edit proposed against an older source says.
    conflict: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GrantExpectation {
    /// The standing after granting, after the code changed, and after
    /// granting again.
    standings: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LayoutExpectation {
    notes: Vec<Note>,
    definition: String,
    rows: usize,
    markdown: String,
    blocks: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreatedNote {
    path: String,
    title: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ImportExpectation {
    created: Vec<CreatedNote>,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "a-refused-read-learns-nothing" => read_case(case),
        "limits-stop-a-plugin" => limits_case(case),
        "an-edit-waits-until-the-reader-accepts" => edit_case(case),
        "changed-code-asks-again" => grant_case(case),
        "a-layout-returns-markdown" => layout_case(case),
        "an-import-waits-for-confirmation" => import_case(case),
        other => Err(format!("unknown plugin acceptance case {other}")),
    }
}

/// Grants, limits, proposals, layouts and imports of sandboxed plugins.
pub fn run(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/plugins", "plugin-host", run_case)
}

/// A plugin that reads `note` and proposes its source with one more line, or
/// answers `{"message":"refused"}` when the read is refused.
fn reader(note: &str) -> String {
    let prefix = format!("{{\"edits\":[{{\"note\":\"{note}\",\"text\":");
    let escaped = prefix.replace('"', "\\\"");
    let buffer = 64_usize.saturating_add(prefix.len());
    format!(
        r#"(module
          (import "mneme" "read_note" (func $read (param i32 i32 i32 i32) (result i32)))
          (import "mneme" "output" (func $output (param i32 i32) (result i32)))
          (memory (export "memory") 1)
          (data (i32.const 0) "{note}")
          (data (i32.const 16) "{{\"message\":\"refused\"}}")
          (data (i32.const 64) "{escaped}")
          (data (i32.const 8192) "\\n- added by a plugin\"}}]}}")
          (func (export "mneme_run") (result i32) (local $length i32)
            (local.set $length (call $read (i32.const 0) (i32.const {name}) (i32.const {buffer}) (i32.const 8000)))
            (if (i32.lt_s (local.get $length) (i32.const 0))
              (then (drop (call $output (i32.const 16) (i32.const 21))) (return (i32.const 0))))
            (memory.copy (i32.add (i32.const {last}) (local.get $length)) (i32.const 8192) (i32.const 25))
            (drop (call $output (i32.const 64) (i32.add (i32.const {extra}) (local.get $length))))
            (i32.const 0)))"#,
        name = note.len(),
        last = buffer.saturating_sub(1),
        extra = prefix.len().saturating_add(24),
    )
}

/// A plugin that answers the JSON `answer` whatever it is asked.
fn constant(answer: &str) -> String {
    let escaped = answer.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        r#"(module
          (import "mneme" "output" (func $output (param i32 i32) (result i32)))
          (memory (export "memory") 1)
          (data (i32.const 0) "{escaped}")
          (func (export "mneme_run") (result i32)
            (drop (call $output (i32.const 0) (i32.const {length})))
            (i32.const 0)))"#,
        length = answer.len()
    )
}

/// Write a plugin named `name` under `root` and load it as the window does.
fn install(
    root: &std::path::Path,
    name: &str,
    manifest_extra: &str,
    capabilities: &[&str],
    wat: &str,
) -> Result<mneme_desktop::notes::workers::plugins::Installed, String> {
    let directory = root.join(name);
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let capabilities: Vec<String> = capabilities
        .iter()
        .map(|capability| format!("\"{capability}\""))
        .collect();
    let manifest = format!(
        r#"{{"format": "mneme.plugin", "name": "{name}", "title": "Test {name}", "version": "1", "abi": 1,
            "capabilities": [{}]{manifest_extra}}}"#,
        capabilities.join(", ")
    );
    std::fs::write(
        directory.join(mneme_desktop::notes::workers::plugins::MANIFEST_FILE),
        manifest,
    )
    .map_err(|error| error.to_string())?;
    let module = wat::parse_str(wat).map_err(|error| error.to_string())?;
    std::fs::write(
        directory.join(mneme_desktop::notes::workers::plugins::MODULE_FILE),
        module,
    )
    .map_err(|error| error.to_string())?;
    mneme_desktop::notes::workers::plugins::load(&directory)
}

const COMMAND: &str = r#", "commands": [{"id": "go", "title": "Go"}]"#;

fn granted(
    capabilities: &[mneme_notes::vault::plugins::Capability],
) -> mneme_notes::vault::plugins::Standing {
    mneme_notes::vault::plugins::Standing::Granted(capabilities.to_vec())
}

fn command(
    installed: &mneme_desktop::notes::workers::plugins::Installed,
    standing: &mneme_notes::vault::plugins::Standing,
    index: Option<std::sync::Arc<mneme_notes::vault::NoteIndex>>,
) -> Result<mneme_notes::vault::plugins::Answer, mneme_desktop::notes::workers::plugins::Stop> {
    mneme_desktop::notes::workers::plugins::run(
        installed,
        standing,
        mneme_desktop::notes::workers::plugins::Request {
            call: mneme_notes::vault::plugins::Call::Command,
            input: mneme_desktop::notes::workers::plugins::command_input("go", None),
            index,
            lease: mneme_desktop::notes::workers::plugins::Lease::default(),
            limits: LIMITS,
        },
    )
}

/// A fresh vault holding `notes`, and its committed index.
fn vault_with(
    notes: &[Note],
) -> Result<
    (
        tempfile::TempDir,
        mneme_desktop::notes::Vault,
        std::sync::Arc<mneme_notes::vault::NoteIndex>,
    ),
    String,
> {
    let (temp, _root, vault) = super::ui::fresh_vault()?;
    for note in notes {
        vault
            .create_note_at_path(
                &note.path,
                mneme_desktop::notes::creation::AuthoredNote {
                    title: &note.title,
                    format: mneme_notes::Format::of_path(&note.path),
                    source: &note.source,
                },
            )
            .map_err(|error| error.to_string())?;
    }
    let index = vault.index().map_err(|error| error.to_string())?;
    Ok((temp, vault, std::sync::Arc::new(index)))
}

const READING: [mneme_notes::vault::plugins::Capability; 3] = [
    mneme_notes::vault::plugins::Capability::NotesRead,
    mneme_notes::vault::plugins::Capability::ProposalsWrite,
    mneme_notes::vault::plugins::Capability::PaletteCommand,
];
const ALL_REQUESTED: [&str; 3] = ["notes.read", "proposals.write", "palette.command"];

fn read_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: ReadExpectation = super::ui::decode(case)?;
    let (_temp, _vault, index) = vault_with(&expected.notes)?;
    let plugins = tempfile::tempdir().map_err(|error| error.to_string())?;
    let present = install(
        plugins.path(),
        "present",
        COMMAND,
        &ALL_REQUESTED,
        &reader(&expected.reads),
    )?;
    let absent = install(
        plugins.path(),
        "absent",
        COMMAND,
        &ALL_REQUESTED,
        &reader(&expected.missing),
    )?;
    let unreadable = granted(&[
        mneme_notes::vault::plugins::Capability::ProposalsWrite,
        mneme_notes::vault::plugins::Capability::PaletteCommand,
    ]);
    let hidden = command(&present, &unreadable, Some(std::sync::Arc::clone(&index)))
        .map_err(|stop| stop.to_string())?;
    let missing = command(
        &absent,
        &granted(&READING),
        Some(std::sync::Arc::clone(&index)),
    )
    .map_err(|stop| stop.to_string())?;
    for (label, answer) in [("ungranted", &hidden), ("missing", &missing)] {
        if answer.message.as_deref() != Some(expected.refused.as_str()) || !answer.edits.is_empty()
        {
            return Err(format!("the {label} read was answered {answer:?}"));
        }
    }
    if hidden != missing {
        return Err("a refused read told a hidden note from a missing one".to_owned());
    }
    let read =
        command(&present, &granted(&READING), Some(index)).map_err(|stop| stop.to_string())?;
    let texts: Vec<&str> = read.edits.iter().map(|edit| edit.text.as_str()).collect();
    if texts != [expected.text.as_str()] {
        return Err(format!("the granted read proposed {texts:?}"));
    }
    Ok(())
}

fn stop_name(
    outcome: &Result<
        mneme_notes::vault::plugins::Answer,
        mneme_desktop::notes::workers::plugins::Stop,
    >,
) -> String {
    match outcome {
        Ok(_) => "answered".to_owned(),
        Err(mneme_desktop::notes::workers::plugins::Stop::Fuel) => "fuel".to_owned(),
        Err(mneme_desktop::notes::workers::plugins::Stop::Memory) => "memory".to_owned(),
        Err(mneme_desktop::notes::workers::plugins::Stop::Trap(_)) => "trap".to_owned(),
        Err(mneme_desktop::notes::workers::plugins::Stop::NotGranted(_)) => {
            "not-granted".to_owned()
        }
        Err(mneme_desktop::notes::workers::plugins::Stop::Silent(_)) => "silent".to_owned(),
        Err(mneme_desktop::notes::workers::plugins::Stop::Malformed(_)) => "malformed".to_owned(),
    }
}

fn limits_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: LimitExpectation = super::ui::decode(case)?;
    let plugins = tempfile::tempdir().map_err(|error| error.to_string())?;
    let standing = granted(&[mneme_notes::vault::plugins::Capability::PaletteCommand]);
    let mut stops = Vec::with_capacity(5);
    for (name, wat) in [
        ("looping", LOOPING),
        ("growing", GROWING),
        ("oversized", OVERSIZED),
        ("trapping", TRAPPING),
        ("recursing", RECURSING),
    ] {
        let installed = install(plugins.path(), name, COMMAND, &["palette.command"], wat)?;
        stops.push(stop_name(&command(&installed, &standing, None)));
    }
    if stops == expected.stops {
        Ok(())
    } else {
        Err(format!("the plugins stopped as {stops:?}"))
    }
}

fn edit_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: EditExpectation = super::ui::decode(case)?;
    let (temp, vault, index) = vault_with(&expected.notes)?;
    let plugins = tempfile::tempdir().map_err(|error| error.to_string())?;
    let installed = install(
        plugins.path(),
        "appender",
        COMMAND,
        &ALL_REQUESTED,
        &reader(&expected.reads),
    )?;
    let answer = command(
        &installed,
        &granted(&READING),
        Some(std::sync::Arc::clone(&index)),
    )
    .map_err(|stop| stop.to_string())?;
    let proposed =
        mneme_desktop::notes::workers::plugins::proposals(&installed, &answer.edits, &index)?;
    let settings = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut store = mneme_desktop::notes::prefs::Store::open(settings.path(), temp.path())?;
    mneme_desktop::notes::workers::plugins::keep_pending(&mut store, &proposed)?;
    let reopened = mneme_desktop::notes::prefs::Store::open(settings.path(), temp.path())?;
    let waiting = mneme_desktop::notes::workers::plugins::pending(&reopened);
    let edit = waiting
        .first()
        .ok_or("the edit did not wait in the vault's settings")?;
    let document = mneme_core::RecordId::from_hex(&edit.document).map_err(str::to_owned)?;
    let committed = |vault: &mneme_desktop::notes::Vault| {
        vault
            .open_note(document)
            .map(|controller| controller.state().source.clone())
            .map_err(|error| error.to_string())
    };
    if index.source(document) != Some(committed(&vault)?.as_str()) {
        return Err("proposing the edit changed the note".to_owned());
    }
    vault
        .accept_proposed(edit)
        .map_err(|error| error.to_string())?;
    if committed(&vault)? != expected.text {
        return Err(format!("accepting committed {:?}", committed(&vault)?));
    }
    match vault.accept_proposed(edit) {
        Err(error) if error.to_string().contains(&expected.conflict) => Ok(()),
        other => Err(format!("accepting a stale edit gave {other:?}")),
    }
}

fn standing_name(standing: &mneme_notes::vault::plugins::Standing) -> &'static str {
    match standing {
        mneme_notes::vault::plugins::Standing::Ungranted => "ungranted",
        mneme_notes::vault::plugins::Standing::Changed => "changed",
        mneme_notes::vault::plugins::Standing::Granted(_) => "granted",
    }
}

fn grant_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: GrantExpectation = super::ui::decode(case)?;
    let plugins = tempfile::tempdir().map_err(|error| error.to_string())?;
    let answer = r#"{"message":"ran"}"#;
    let first = install(
        plugins.path(),
        "steady",
        COMMAND,
        &["palette.command"],
        &constant(answer),
    )?;
    let commands = [mneme_notes::vault::plugins::Capability::PaletteCommand];
    let kept = mneme_notes::vault::plugins::grant(&first.manifest, &first.digest, &commands)?;
    let mut standings = Vec::with_capacity(3);
    let before = mneme_notes::vault::plugins::standing(&first.manifest, &first.digest, Some(&kept));
    standings.push(standing_name(&before));
    command(&first, &before, None).map_err(|stop| stop.to_string())?;
    let changed = install(
        plugins.path(),
        "steady",
        COMMAND,
        &["palette.command"],
        &constant(r#"{"message":"changed"}"#),
    )?;
    let after =
        mneme_notes::vault::plugins::standing(&changed.manifest, &changed.digest, Some(&kept));
    standings.push(standing_name(&after));
    if !matches!(
        command(&changed, &after, None),
        Err(mneme_desktop::notes::workers::plugins::Stop::NotGranted(_))
    ) {
        return Err("changed code ran on its old grant".to_owned());
    }
    let again = mneme_notes::vault::plugins::grant(&changed.manifest, &changed.digest, &commands)?;
    let regranted =
        mneme_notes::vault::plugins::standing(&changed.manifest, &changed.digest, Some(&again));
    standings.push(standing_name(&regranted));
    command(&changed, &regranted, None).map_err(|stop| stop.to_string())?;
    if standings == expected.standings {
        Ok(())
    } else {
        Err(format!("the standings were {standings:?}"))
    }
}

fn layout_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: LayoutExpectation = super::ui::decode(case)?;
    let (_temp, _vault, index) = vault_with(&expected.notes)?;
    let view = mneme_notes::listing::query::parse(&expected.definition)?;
    let name = view.plugin.clone().ok_or("the view names no plugin")?;
    let shown = mneme_notes::listing::query::run(&index, &view);
    if shown.rows.len() != expected.rows {
        return Err(format!("the view has {} rows", shown.rows.len()));
    }
    let plugins = tempfile::tempdir().map_err(|error| error.to_string())?;
    let answer = serde_json::json!({ "markdown": expected.markdown }).to_string();
    let installed = install(
        plugins.path(),
        &name,
        r#", "layout": "Beds""#,
        &["view.layout"],
        &constant(&answer),
    )?;
    let request = mneme_desktop::notes::workers::plugins::layout_input(&shown);
    let lay = |standing: &mneme_notes::vault::plugins::Standing| {
        mneme_desktop::notes::workers::plugins::run(
            &installed,
            standing,
            mneme_desktop::notes::workers::plugins::Request {
                call: mneme_notes::vault::plugins::Call::Layout,
                input: request.clone(),
                index: Some(std::sync::Arc::clone(&index)),
                lease: mneme_desktop::notes::workers::plugins::Lease::default(),
                limits: LIMITS,
            },
        )
    };
    let ungranted = granted(&[]);
    if !matches!(
        lay(&ungranted),
        Err(mneme_desktop::notes::workers::plugins::Stop::NotGranted(_))
    ) {
        return Err("a plugin without view.layout laid a view out".to_owned());
    }
    let answer = lay(&granted(&[
        mneme_notes::vault::plugins::Capability::ViewLayout,
    ]))
    .map_err(|stop| stop.to_string())?;
    let blocks: Vec<&'static str> = mneme_desktop::preview::parse_in(
        mneme_notes::Format::Markdown,
        answer.markdown.as_deref().unwrap_or_default(),
    )
    .iter()
    .map(super::reading::kind)
    .collect();
    if blocks == expected.blocks {
        Ok(())
    } else {
        Err(format!("the layout rendered {blocks:?}"))
    }
}

fn import_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: ImportExpectation = super::ui::decode(case)?;
    let (_temp, vault, _index) = vault_with(&[])?;
    let notes: Vec<serde_json::Value> = expected
        .created
        .iter()
        .map(
            |note| serde_json::json!({ "path": note.path, "title": note.title, "text": note.text }),
        )
        .collect();
    let answer = serde_json::json!({ "notes": notes }).to_string();
    let plugins = tempfile::tempdir().map_err(|error| error.to_string())?;
    let installed = install(
        plugins.path(),
        "importer",
        r#", "importer": "Import beds""#,
        &["import.files"],
        &constant(&answer),
    )?;
    let request = mneme_desktop::notes::workers::plugins::import_input(&[(
        "beds.csv".to_owned(),
        "Beans,9".to_owned(),
    )]);
    let converted = mneme_desktop::notes::workers::plugins::run(
        &installed,
        &granted(&[mneme_notes::vault::plugins::Capability::ImportFiles]),
        mneme_desktop::notes::workers::plugins::Request {
            call: mneme_notes::vault::plugins::Call::Import,
            input: request,
            index: None,
            lease: mneme_desktop::notes::workers::plugins::Lease::default(),
            limits: LIMITS,
        },
    )
    .map_err(|stop| stop.to_string())?;
    let titles = |vault: &mneme_desktop::notes::Vault| -> Result<Vec<String>, String> {
        let index = vault.index().map_err(|error| error.to_string())?;
        Ok(index.notes().map(|note| note.title.clone()).collect())
    };
    if !titles(&vault)?.is_empty() {
        return Err("converting the files wrote notes before the reader confirmed".to_owned());
    }
    let (committed, failed) = vault.commit_created(&converted.created);
    let paths: Vec<&str> = expected
        .created
        .iter()
        .map(|note| note.path.as_str())
        .collect();
    if !failed.is_empty() || committed != paths {
        return Err(format!(
            "confirming committed {committed:?} and failed {failed:?}"
        ));
    }
    let expected_titles: Vec<String> = expected
        .created
        .iter()
        .map(|note| note.title.clone())
        .collect();
    if titles(&vault)? == expected_titles {
        Ok(())
    } else {
        Err(format!("the vault holds {:?}", titles(&vault)?))
    }
}

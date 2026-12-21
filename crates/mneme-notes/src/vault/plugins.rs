//! Plugin manifests, the capabilities a reader grants for one vault, and what
//! a plugin's answer may carry.
//!
//! A plugin is a WebAssembly module with a manifest beside it. The manifest
//! names the plugin and asks for capabilities; the reader grants some or all
//! of them for one vault, and a grant holds only for the digest of the
//! manifest and module it was given to, so changed code asks again. A plugin
//! never writes: what it would change comes back in its answer, and this
//! module decides which parts of an answer a call may carry. Running the
//! module, reading its files and keeping grants are the shell's.

/// The host interface version this build implements.
pub const ABI: u32 = 1;
/// Characters of a plugin name or command id at most.
pub const NAME_LIMIT: usize = 48;
/// Characters of a title or version at most.
pub const TITLE_LIMIT: usize = 80;
/// Commands one manifest declares at most.
pub const COMMAND_LIMIT: usize = 16;
/// Note edits one answer proposes at most.
pub const EDIT_LIMIT: usize = 16;
/// Notes one import answer creates at most.
pub const CREATED_LIMIT: usize = 256;
/// Bytes of one proposed or created note, or of a layout's Markdown, at most.
pub const TEXT_BYTE_LIMIT: usize = 1_048_576;
/// Characters of an answer's message at most.
pub const MESSAGE_LIMIT: usize = 500;

/// One thing a reader may grant a plugin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Capability {
    /// Read committed note sources of the vault through the note index.
    NotesRead,
    /// Propose note edits, which wait in the Inbox for the reader.
    ProposalsWrite,
    /// Add commands to the palette.
    PaletteCommand,
    /// Receive the rows of the view blocks that name the plugin, and lay them
    /// out.
    ViewLayout,
    /// Turn files the reader picked into new notes the reader confirms.
    ImportFiles,
}

/// Every capability, in the order the window lists them.
pub const CAPABILITIES: [Capability; 5] = [
    Capability::NotesRead,
    Capability::ProposalsWrite,
    Capability::PaletteCommand,
    Capability::ViewLayout,
    Capability::ImportFiles,
];

impl Capability {
    const fn metadata(self) -> (&'static str, &'static str) {
        match self {
            Capability::NotesRead => ("notes.read", "read your committed notes"),
            Capability::ProposalsWrite => (
                "proposals.write",
                "propose note edits you review in the Inbox",
            ),
            Capability::PaletteCommand => ("palette.command", "add commands to the palette"),
            Capability::ViewLayout => (
                "view.layout",
                "receive and lay out the rows of the views that name it",
            ),
            Capability::ImportFiles => {
                ("import.files", "turn files you pick into notes you confirm")
            }
        }
    }

    /// The capability's manifest name, such as `notes.read`.
    pub const fn name(self) -> &'static str {
        self.metadata().0
    }

    /// What granting the capability allows, in the reader's words.
    pub const fn describe(self) -> &'static str {
        self.metadata().1
    }

    /// The capability a manifest name stands for.
    pub fn parse(name: &str) -> Option<Capability> {
        CAPABILITIES
            .into_iter()
            .find(|capability| capability.name() == name)
    }
}

/// A manifest's fields as written, before they are checked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Declared {
    pub name: String,
    pub title: String,
    pub version: String,
    pub abi: u32,
    pub capabilities: Vec<String>,
    /// Palette commands as `(id, title)`.
    pub commands: Vec<(String, String)>,
    /// The title of the plugin's importer, when it has one.
    pub importer: Option<String>,
    /// The title of the plugin's view layout, when it has one.
    pub layout: Option<String>,
}

/// One palette command a plugin declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub id: String,
    pub title: String,
}

/// A checked manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub name: String,
    pub title: String,
    pub version: String,
    /// The requested capabilities, in [`CAPABILITIES`] order, each once.
    pub capabilities: Vec<Capability>,
    pub commands: Vec<Command>,
    pub importer: Option<String>,
    pub layout: Option<String>,
}

impl Manifest {
    /// Whether the manifest asks for `capability`.
    pub fn is_requesting(&self, capability: Capability) -> bool {
        self.capabilities.contains(&capability)
    }
}

/// Check a manifest as written: its interface version, names and limits, and
/// that every extension point it declares comes with the capability it needs
/// and every such capability with its extension point.
pub fn check(declared: Declared) -> Result<Manifest, String> {
    if declared.abi != ABI {
        return Err(format!(
            "it needs host interface {}, and this Mneme offers {ABI}",
            declared.abi
        ));
    }
    check_name(&declared.name, "plugin name")?;
    check_title(&declared.title, "title")?;
    check_title(&declared.version, "version")?;
    let capabilities = requested(&declared.capabilities)?;
    let commands = checked_commands(&declared.commands, &capabilities)?;
    let importer = extension(
        declared.importer,
        Capability::ImportFiles,
        &capabilities,
        "importer",
    )?;
    let layout = extension(
        declared.layout,
        Capability::ViewLayout,
        &capabilities,
        "layout",
    )?;
    Ok(Manifest {
        name: declared.name,
        title: declared.title,
        version: declared.version,
        capabilities,
        commands,
        importer,
        layout,
    })
}

fn requested(names: &[String]) -> Result<Vec<Capability>, String> {
    let mut capabilities = Vec::with_capacity(CAPABILITIES.len());
    for name in names.iter().take(CAPABILITIES.len().saturating_add(1)) {
        let capability = Capability::parse(name)
            .ok_or_else(|| format!("it asks for the unknown capability {name:?}"))?;
        if capabilities.contains(&capability) {
            return Err(format!("it asks for {name} twice"));
        }
        capabilities.push(capability);
    }
    if names.len() > CAPABILITIES.len() {
        return Err("it asks for more capabilities than there are".to_owned());
    }
    Ok(CAPABILITIES
        .into_iter()
        .filter(|capability| capabilities.contains(capability))
        .collect())
}

fn checked_commands(
    declared: &[(String, String)],
    capabilities: &[Capability],
) -> Result<Vec<Command>, String> {
    let is_granted_kind = capabilities.contains(&Capability::PaletteCommand);
    if declared.is_empty() == is_granted_kind {
        return Err(if is_granted_kind {
            "it asks for palette.command but declares no command".to_owned()
        } else {
            "it declares commands without asking for palette.command".to_owned()
        });
    }
    if declared.len() > COMMAND_LIMIT {
        return Err(format!("it declares more than {COMMAND_LIMIT} commands"));
    }
    let mut commands = Vec::with_capacity(declared.len());
    for (id, title) in declared {
        check_name(id, "command id")?;
        check_title(title, "command title")?;
        if commands.iter().any(|command: &Command| &command.id == id) {
            return Err(format!("it declares the command {id} twice"));
        }
        commands.push(Command {
            id: id.clone(),
            title: title.clone(),
        });
    }
    Ok(commands)
}

fn extension(
    title: Option<String>,
    capability: Capability,
    capabilities: &[Capability],
    label: &str,
) -> Result<Option<String>, String> {
    match (title, capabilities.contains(&capability)) {
        (Some(title), true) => {
            check_title(&title, label)?;
            Ok(Some(title))
        }
        (None, false) => Ok(None),
        (Some(_), false) => Err(format!(
            "it declares a {label} without asking for {}",
            capability.name()
        )),
        (None, true) => Err(format!(
            "it asks for {} but declares no {label}",
            capability.name()
        )),
    }
}

/// A plugin name or command id: lowercase ASCII letters, digits and hyphens,
/// starting with a letter or digit.
fn check_name(name: &str, label: &str) -> Result<(), String> {
    let is_shaped = name
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    let is_led = name
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    if is_shaped && is_led && name.len() <= NAME_LIMIT {
        Ok(())
    } else {
        Err(format!(
            "its {label} {name:?} is not 1 to {NAME_LIMIT} lowercase letters, digits and hyphens"
        ))
    }
}

fn check_title(title: &str, label: &str) -> Result<(), String> {
    let length = title.chars().count();
    if title.trim().is_empty() || length > TITLE_LIMIT || title.chars().any(char::is_control) {
        Err(format!(
            "its {label} is empty, longer than {TITLE_LIMIT} characters or holds control characters"
        ))
    } else {
        Ok(())
    }
}

/// What the reader granted one plugin in one vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    /// The digest of the manifest and module the grant was given to.
    pub digest: String,
    pub capabilities: Vec<Capability>,
}

/// Grant `chosen` to the plugin whose manifest and module have `digest`.
/// Every chosen capability must be one the manifest asks for.
pub fn grant(manifest: &Manifest, digest: &str, chosen: &[Capability]) -> Result<Grant, String> {
    if let Some(unrequested) = chosen
        .iter()
        .find(|capability| !manifest.is_requesting(**capability))
    {
        return Err(format!(
            "{} does not ask for {}",
            manifest.name,
            unrequested.name()
        ));
    }
    Ok(Grant {
        digest: digest.to_owned(),
        capabilities: CAPABILITIES
            .into_iter()
            .filter(|capability| chosen.contains(capability))
            .collect(),
    })
}

/// Whether a plugin runs in a vault, and with what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// The reader has granted it nothing in this vault.
    Ungranted,
    /// Its grant was given to other code; it does not run until granted again.
    Changed,
    /// It runs with these capabilities, each one its manifest asks for.
    Granted(Vec<Capability>),
}

impl Standing {
    /// Whether the plugin runs with `capability`.
    pub fn is_allowed(&self, capability: Capability) -> bool {
        match self {
            Standing::Granted(capabilities) => capabilities.contains(&capability),
            Standing::Ungranted | Standing::Changed => false,
        }
    }
}

/// The standing of a plugin whose manifest and module have `digest`, under
/// the grant the vault keeps for its name.
pub fn standing(manifest: &Manifest, digest: &str, grant: Option<&Grant>) -> Standing {
    match grant {
        None => Standing::Ungranted,
        Some(kept) if kept.digest != digest => Standing::Changed,
        Some(kept) => Standing::Granted(
            CAPABILITIES
                .into_iter()
                .filter(|capability| {
                    kept.capabilities.contains(capability) && manifest.is_requesting(*capability)
                })
                .collect(),
        ),
    }
}

/// What the window asks a plugin to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    /// Run one of its palette commands.
    Command,
    /// Lay out the rows of a view that names it.
    Layout,
    /// Convert the files the reader picked.
    Import,
}

impl Call {
    /// The capability the call needs.
    pub const fn capability(self) -> Capability {
        match self {
            Call::Command => Capability::PaletteCommand,
            Call::Layout => Capability::ViewLayout,
            Call::Import => Capability::ImportFiles,
        }
    }

    /// The call's name in the host interface.
    pub const fn name(self) -> &'static str {
        match self {
            Call::Command => "command",
            Call::Layout => "layout",
            Call::Import => "import",
        }
    }
}

/// An answer's fields as the plugin wrote them, before they are checked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reply {
    pub message: Option<String>,
    /// Proposed edits as `(note name, whole new text)`.
    pub edits: Vec<(String, String)>,
    pub markdown: Option<String>,
    /// Notes to create as `(path, title, text)`.
    pub created: Vec<(String, String, String)>,
}

/// A note edit a plugin proposes: the note's name as the plugin wrote it, and
/// the note's whole new text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub note: String,
    pub text: String,
}

/// A note an import would create.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Created {
    pub path: String,
    pub title: String,
    pub text: String,
}

/// A checked answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub message: Option<String>,
    pub edits: Vec<Edit>,
    pub markdown: Option<String>,
    pub created: Vec<Created>,
}

/// Check what a plugin answered to `call` while it stood at `standing`: the
/// call's own capability, edits only from a command with `proposals.write`,
/// Markdown only from a layout, which must return it, created notes only from
/// an import, and every limit.
pub fn answer(call: Call, standing: &Standing, reply: Reply) -> Result<Answer, String> {
    if !standing.is_allowed(call.capability()) {
        return Err(format!("it is not granted {}", call.capability().name()));
    }
    if reply
        .message
        .as_ref()
        .is_some_and(|message| message.chars().count() > MESSAGE_LIMIT)
    {
        return Err(format!(
            "its message is longer than {MESSAGE_LIMIT} characters"
        ));
    }
    let edits = checked_edits(call, standing, reply.edits)?;
    let markdown = checked_markdown(call, reply.markdown)?;
    let created = checked_created(call, reply.created)?;
    Ok(Answer {
        message: reply.message,
        edits,
        markdown,
        created,
    })
}

fn checked_edits(
    call: Call,
    standing: &Standing,
    edits: Vec<(String, String)>,
) -> Result<Vec<Edit>, String> {
    if edits.is_empty() {
        return Ok(Vec::new());
    }
    if call != Call::Command {
        return Err(format!("a {} answer cannot propose edits", call.name()));
    }
    if !standing.is_allowed(Capability::ProposalsWrite) {
        return Err("it proposes edits but is not granted proposals.write".to_owned());
    }
    if edits.len() > EDIT_LIMIT {
        return Err(format!("it proposes more than {EDIT_LIMIT} edits"));
    }
    edits
        .into_iter()
        .map(|(note, text)| {
            if note.trim().is_empty() {
                Err("it proposes an edit that names no note".to_owned())
            } else if text.len() > TEXT_BYTE_LIMIT {
                Err(format!(
                    "its edit of {note} is larger than {TEXT_BYTE_LIMIT} bytes"
                ))
            } else {
                Ok(Edit { note, text })
            }
        })
        .collect()
}

fn checked_markdown(call: Call, markdown: Option<String>) -> Result<Option<String>, String> {
    match (call, markdown) {
        (Call::Layout, Some(text)) if text.len() > TEXT_BYTE_LIMIT => {
            Err(format!("its layout is larger than {TEXT_BYTE_LIMIT} bytes"))
        }
        (Call::Layout, Some(text)) => Ok(Some(text)),
        (Call::Layout, None) => Err("a layout answer must return markdown".to_owned()),
        (Call::Command | Call::Import, Some(_)) => {
            Err(format!("a {} answer cannot return markdown", call.name()))
        }
        (Call::Command | Call::Import, None) => Ok(None),
    }
}

fn checked_created(
    call: Call,
    created: Vec<(String, String, String)>,
) -> Result<Vec<Created>, String> {
    if created.is_empty() {
        return Ok(Vec::new());
    }
    if call != Call::Import {
        return Err(format!("a {} answer cannot create notes", call.name()));
    }
    if created.len() > CREATED_LIMIT {
        return Err(format!("it creates more than {CREATED_LIMIT} notes"));
    }
    created
        .into_iter()
        .map(|(path, title, text)| {
            if path.trim().is_empty() || title.trim().is_empty() {
                Err("it creates a note without a path or title".to_owned())
            } else if text.len() > TEXT_BYTE_LIMIT {
                Err(format!(
                    "its note {path} is larger than {TEXT_BYTE_LIMIT} bytes"
                ))
            } else {
                Ok(Created { path, title, text })
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    fn declared() -> super::Declared {
        super::Declared {
            name: "word-count".to_owned(),
            title: "Word count".to_owned(),
            version: "1.0.0".to_owned(),
            abi: super::ABI,
            capabilities: vec![
                "palette.command".to_owned(),
                "notes.read".to_owned(),
                "proposals.write".to_owned(),
            ],
            commands: vec![("count".to_owned(), "Count words".to_owned())],
            importer: None,
            layout: None,
        }
    }

    #[test]
    fn a_manifest_lists_its_capabilities_in_order_and_ties_extensions_to_them() {
        let manifest = super::check(declared()).expect("manifest");
        assert_eq!(
            manifest.capabilities,
            vec![
                super::Capability::NotesRead,
                super::Capability::ProposalsWrite,
                super::Capability::PaletteCommand,
            ]
        );
        let mut layout_without_capability = declared();
        layout_without_capability.layout = Some("Timeline".to_owned());
        assert!(super::check(layout_without_capability).is_err());
        let mut capability_without_commands = declared();
        capability_without_commands.commands.clear();
        assert!(super::check(capability_without_commands).is_err());
        let mut unknown = declared();
        unknown.capabilities.push("network.fetch".to_owned());
        assert!(super::check(unknown).is_err());
        let mut repeated = declared();
        repeated.capabilities.push("notes.read".to_owned());
        assert!(super::check(repeated).is_err());
        let mut future = declared();
        future.abi = super::ABI.saturating_add(1);
        assert!(super::check(future).is_err());
        let mut path_name = declared();
        path_name.name = "../escape".to_owned();
        assert!(super::check(path_name).is_err());
    }

    #[test]
    fn a_grant_holds_only_for_its_digest_and_only_what_was_asked() {
        let manifest = super::check(declared()).expect("manifest");
        assert!(
            super::grant(&manifest, "abc", &[super::Capability::ImportFiles]).is_err(),
            "an unrequested capability cannot be granted"
        );
        let kept =
            super::grant(&manifest, "abc", &[super::Capability::PaletteCommand]).expect("grant");
        assert_eq!(
            super::standing(&manifest, "abc", Some(&kept)),
            super::Standing::Granted(vec![super::Capability::PaletteCommand])
        );
        assert_eq!(
            super::standing(&manifest, "abd", Some(&kept)),
            super::Standing::Changed,
            "changed code does not run on the old grant"
        );
        assert_eq!(
            super::standing(&manifest, "abc", None),
            super::Standing::Ungranted
        );
        assert!(!super::Standing::Changed.is_allowed(super::Capability::PaletteCommand));
    }

    #[test]
    fn an_answer_carries_only_what_its_call_and_grant_allow() {
        let commands = super::Standing::Granted(vec![super::Capability::PaletteCommand]);
        let edit = super::Reply {
            edits: vec![("Garden".to_owned(), "new".to_owned())],
            ..super::Reply::default()
        };
        assert!(
            super::answer(super::Call::Command, &commands, edit.clone()).is_err(),
            "edits need proposals.write"
        );
        let proposing = super::Standing::Granted(vec![
            super::Capability::ProposalsWrite,
            super::Capability::PaletteCommand,
        ]);
        let checked =
            super::answer(super::Call::Command, &proposing, edit.clone()).expect("answer");
        assert_eq!(checked.edits.len(), 1);
        assert!(
            super::answer(super::Call::Layout, &proposing, edit).is_err(),
            "a call needs its own capability"
        );
        let laying_out = super::Standing::Granted(vec![super::Capability::ViewLayout]);
        assert!(
            super::answer(super::Call::Layout, &laying_out, super::Reply::default()).is_err(),
            "a layout must return markdown"
        );
        let laying_and_proposing = super::Standing::Granted(vec![
            super::Capability::ProposalsWrite,
            super::Capability::ViewLayout,
        ]);
        let layout_with_edits = super::Reply {
            edits: vec![("Garden".to_owned(), "new".to_owned())],
            markdown: Some("# Beds".to_owned()),
            ..super::Reply::default()
        };
        assert!(
            super::answer(
                super::Call::Layout,
                &laying_and_proposing,
                layout_with_edits
            )
            .is_err(),
            "a layout cannot propose edits even when the plugin may"
        );
        let created = super::Reply {
            created: vec![("a.md".to_owned(), "A".to_owned(), "x".to_owned())],
            ..super::Reply::default()
        };
        assert!(super::answer(super::Call::Command, &commands, created).is_err());
    }
}

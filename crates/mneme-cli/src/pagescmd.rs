//! Bounded original/page export, durable page jobs and the official worker.

pub(crate) mod convert;
mod epub;
mod jobs;
mod paddle;

#[derive(clap::Subcommand)]
// Every parsed pages subcommand requires its own handler.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum Command {
    /// Retain an exact PNG/JPEG or PDF and create its note, without inference.
    Import(ImportArgs),
    /// Convert a retained PDF into a derived AsciiDoc companion and/or EPUB 3 export.
    Convert(convert::Args),
    /// Recognize pending pages; Ctrl-C durably stops and reaps the worker.
    Recognize(jobs::Args),
    /// Explicitly retry uncertain/failed/cancelled pages and continue the job.
    Retry(jobs::Args),
    /// Read each page's durable state without running recognition.
    Status(jobs::Args),
    /// Export exact retained original bytes, never a reduced derivative.
    Original {
        root: std::path::PathBuf,
        capture: String,
        output: std::path::PathBuf,
        #[arg(long)]
        scope: String,
    },
    /// Export a page image. PDF renders are explicitly noncanonical.
    Render {
        root: std::path::PathBuf,
        capture: String,
        output: std::path::PathBuf,
        #[arg(long)]
        scope: String,
        /// Zero-based original page index.
        #[arg(long, default_value_t = 0)]
        page: u32,
        #[arg(long)]
        renderer: Option<std::path::PathBuf>,
    },
    /// Inspect the actual pinned artifact definition without inference.
    Definition {
        #[arg(long)]
        handwriting: Option<std::path::PathBuf>,
    },
    /// Answer one engine recognition unit with the official PaddleOCR pipeline.
    Paddle(paddle::Args),
}

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Import(args) => import(&args),
        Command::Convert(args) => convert::run(&args),
        Command::Recognize(args) => jobs::run(&args, jobs::Action::Recognize),
        Command::Retry(args) => jobs::run(&args, jobs::Action::Retry),
        Command::Status(args) => jobs::run(&args, jobs::Action::Status),
        Command::Original {
            root,
            capture,
            output,
            scope,
        } => {
            let vault =
                mneme_desktop::notes::Vault::open(&root, "cli", crate::parse_scope_id(&scope)?);
            let capture = pin(&capture)?;
            let bytes = vault.page_original(capture).map_err(failure)?;
            write_new(&output, &bytes)?;
            crate::print_json(
                &serde_json::json!({"source":capture.source().to_hex(),"revision":capture.revision().to_hex(),"bytes":bytes.len(),"output":output,"original":true,"sha256":mneme_recall::inference::input_digest(&bytes)}),
            )?;
            Ok(std::process::ExitCode::SUCCESS)
        }
        Command::Render {
            root,
            capture,
            output,
            scope,
            page,
            renderer,
        } => {
            let renderer = renderer_settings(renderer.as_deref())?;
            let vault =
                mneme_desktop::notes::Vault::open(&root, "cli", crate::parse_scope_id(&scope)?);
            let image = vault
                .page_bytes(pin(&capture)?, page, renderer.as_ref())
                .map_err(failure)?;
            write_new(&output, &image.bytes)?;
            crate::print_json(
                &serde_json::json!({"page":page,"width":image.width,"height":image.height,"is-rendered":image.is_rendered,"canonical-original":!image.is_rendered,"output":output}),
            )?;
            Ok(std::process::ExitCode::SUCCESS)
        }
        Command::Definition { handwriting } => {
            let settings = jobs::settings(handwriting.as_deref())?;
            let (recognizer, definition) = settings.profile().map_err(crate::CliError::Message)?;
            crate::print_json(
                &serde_json::json!({"definition":definition,"model":recognizer.model,"runtime":recognizer.runtime,"adapter":recognizer.adapter,"preprocessing":recognizer.preprocessing,"configuration":recognizer.configuration}),
            )?;
            Ok(std::process::ExitCode::SUCCESS)
        }
        Command::Paddle(args) => paddle::run(&args),
    }
}

#[derive(clap::Args)]
pub(crate) struct ImportArgs {
    root: std::path::PathBuf,
    file: std::path::PathBuf,
    #[arg(long)]
    scope: String,
    #[arg(long, default_value = "cli")]
    actor: String,
    #[arg(long)]
    title: Option<String>,
    /// Explicit page-renderer.json. Images need no renderer.
    #[arg(long)]
    renderer: Option<std::path::PathBuf>,
    /// Optionally convert an imported PDF immediately into AsciiDoc and/or EPUB 3.
    #[arg(long, value_enum)]
    convert: Option<convert::Format>,
}

fn import(args: &ImportArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let file = args.file.as_path();
    let bytes = read_file(
        file,
        mneme_desktop::model::media::pages::MAX_PAGES_ORIGINAL_BYTES as u64,
    )?;
    let name = import_file_name(file)?;
    let title = import_title(args, file);
    let is_pdf = bytes.starts_with(b"%PDF-");
    let imported = import_media(args, &bytes, name, &title, is_pdf)?;
    let prefix = if is_pdf { "mneme-pages" } else { "mneme-image" };
    let converted = import_conversion(args, imported.capture, is_pdf)?;
    crate::print_json(
        &serde_json::json!({"document":imported.document.to_hex(),"title":imported.title,"capture":format!("{prefix}:{}/{}",imported.capture.source().to_hex(),imported.capture.revision().to_hex()),"page-count":imported.page_count,"recognition":"not-queued","original-retained":true,"converted":converted}),
    )?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// The exact input filename retained as the source's file-name hint.
fn import_file_name(file: &std::path::Path) -> Result<&std::ffi::OsStr, crate::CliError> {
    file.file_name()
        .ok_or_else(|| crate::CliError::Message("input has no filename".to_owned()))
}

/// The note title: an explicit `--title`, else the input file stem.
fn import_title(args: &ImportArgs, file: &std::path::Path) -> String {
    args.title.as_deref().map_or_else(
        || {
            file.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        },
        str::to_owned,
    )
}

/// Admit the exact original bytes and create the page note.
fn import_media(
    args: &ImportArgs,
    bytes: &[u8],
    name: &std::ffi::OsStr,
    title: &str,
    is_pdf: bool,
) -> Result<mneme_desktop::model::media::pages::Imported, crate::CliError> {
    // An image import does not consult a potentially unavailable PDF runtime.
    let renderer = if is_pdf {
        renderer_settings(args.renderer.as_deref())?
    } else {
        None
    };
    let vault = mneme_desktop::notes::Vault::open(
        &args.root,
        &args.actor,
        crate::parse_scope_id(&args.scope)?,
    );
    let name = name.to_string_lossy();
    vault
        .import_pages(bytes, title, &name, renderer.as_ref())
        .map_err(failure)
}

/// Convert a just-imported PDF only when `--convert` requested a target.
fn import_conversion(
    args: &ImportArgs,
    capture: mneme_core::SourcePin,
    is_pdf: bool,
) -> Result<Option<serde_json::Value>, crate::CliError> {
    let Some(format) = args.convert else {
        return Ok(None);
    };
    if !is_pdf {
        return Err(crate::CliError::Message(
            "--convert requires an application/pdf input".to_owned(),
        ));
    }
    let scope = crate::parse_scope_id(&args.scope)?;
    let options = import_conversion_options(args, format);
    convert::export_source(&args.root, &args.actor, &scope, capture, options).map(Some)
}

/// Local, offline conversion policy for an immediate import conversion.
fn import_conversion_options(args: &ImportArgs, format: convert::Format) -> convert::Options<'_> {
    convert::Options {
        format,
        backend: convert::Backend::Auto,
        out: None,
        allow_network: false,
        source_url: None,
        title: args.title.as_deref(),
        path: None,
        retain_epub: matches!(format, convert::Format::Epub | convert::Format::Both),
    }
}

fn renderer_settings(
    file: Option<&std::path::Path>,
) -> Result<Option<mneme_desktop::model::media::pages::Renderer>, crate::CliError> {
    if let Some(file) = file {
        let json = read_file(file, 64 * 1024)?;
        return mneme_desktop::model::media::pages::Renderer::from_json(
            std::str::from_utf8(&json).map_err(failure)?,
        )
        .map(Some)
        .map_err(crate::CliError::Message);
    }
    let directory = mneme_desktop::notes::prefs::Store::directory();
    mneme_desktop::model::media::pages::Renderer::load(directory.as_deref())
        .map_err(crate::CliError::Message)
}

fn pin(named: &str) -> Result<mneme_core::SourcePin, crate::CliError> {
    let target = named
        .strip_prefix("mneme-pages:")
        .or_else(|| named.strip_prefix("mneme-image:"))
        .unwrap_or(named);
    let (source, revision) = target.split_once('/').ok_or_else(|| {
        crate::CliError::Message(
            "capture must be SOURCE/REVISION or a pinned mneme-pages/mneme-image target".to_owned(),
        )
    })?;
    let record = mneme_core::RecordId::from_hex(source)
        .map_err(|message| crate::CliError::Message(message.to_owned()))?;
    let revision_id = mneme_core::RevisionId::from_hex(revision)
        .map_err(|message| crate::CliError::Message(message.to_owned()))?;
    if source != record.to_hex() || revision != revision_id.to_hex() {
        return Err(crate::CliError::Message(
            "capture IDs must be canonical lowercase hexadecimal".to_owned(),
        ));
    }
    Ok(mneme_core::SourcePin::new(record, revision_id))
}

fn read_file(path: &std::path::Path, bound: u64) -> Result<Vec<u8>, crate::CliError> {
    let metadata = std::fs::symlink_metadata(path).map_err(failure)?;
    if !metadata.is_file() || metadata.len() > bound {
        return Err(crate::CliError::Message(format!(
            "{} must be a regular file of at most {bound} bytes",
            path.display()
        )));
    }
    let file = std::fs::File::open(path).map_err(failure)?;
    let opened = file.metadata().map_err(failure)?;
    if !opened.is_file() || opened.len() > bound {
        return Err(crate::CliError::Message(
            "input changed while it was opened".to_owned(),
        ));
    }
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(file, bound + 1), &mut bytes)
        .map_err(failure)?;
    if bytes.len() as u64 > bound || bytes.len() as u64 != opened.len() {
        return Err(crate::CliError::Message(
            "input changed or exceeded its read bound".to_owned(),
        ));
    }
    Ok(bytes)
}

fn write_new(path: &std::path::Path, bytes: &[u8]) -> Result<(), crate::CliError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path).map_err(failure)?;
    std::io::Write::write_all(&mut file, bytes).map_err(failure)?;
    file.sync_all().map_err(failure)
}

fn failure(error: impl std::fmt::Display) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

#[cfg(test)]
mod tests {
    #![allow(
        unknown_lints,
        no_unwrap,
        no_expect,
        clippy::unwrap_used,
        clippy::expect_used
    )]

    #[test]
    fn original_export_never_overwrites_an_existing_destination() {
        let directory = tempfile::tempdir().expect("export directory");
        let path = directory.path().join("original.pdf");
        super::write_new(&path, b"first exact original").expect("new export");
        assert!(super::write_new(&path, b"another original").is_err());
        assert_eq!(
            std::fs::read(path).expect("kept destination"),
            b"first exact original"
        );
    }
}

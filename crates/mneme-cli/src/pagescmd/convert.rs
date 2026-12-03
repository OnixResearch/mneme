//! Convert retained PDFs into searchable AsciiDoc companions and EPUB 3 exports.

const MAX_TOOL_SECONDS: u64 = 60;
const MAX_TEXT_BYTES: usize = 16 * 1024 * 1024;
const MAX_INFO_BYTES: usize = 256 * 1024;
const MAX_HTML_BYTES: usize = 16 * 1024 * 1024;
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Format {
    Adoc,
    Epub,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Backend {
    Auto,
    ArxivHtml,
    Pdftotext,
    OcriaNano,
    UnlimitedOcr,
}

#[derive(clap::Args)]
pub(crate) struct Args {
    root: std::path::PathBuf,
    #[arg(long)]
    scope: String,
    /// Source pin: SOURCE/REVISION, SOURCE@REVISION, or mneme-pages:SOURCE/REVISION.
    #[arg(long)]
    source: String,
    #[arg(long, value_enum, default_value_t = Format::Adoc)]
    format: Format,
    #[arg(long, value_enum, default_value_t = Backend::Auto)]
    backend: Backend,
    /// Optional output directory for `.adoc` / `.epub` exports.
    #[arg(long)]
    out: Option<std::path::PathBuf>,
    #[arg(long, default_value = "cli")]
    actor: String,
    /// Opt in to fetching structured upstream HTML5 (e.g. arxiv.org/html).
    #[arg(long)]
    allow_network: bool,
    /// Optional upstream URL hint (e.g. https://arxiv.org/abs/2610.02202).
    #[arg(long)]
    source_url: Option<String>,
    /// Optional explicit document title override.
    #[arg(long)]
    title: Option<String>,
    /// Optional workspace-relative path for the derived `.adoc` note.
    #[arg(long)]
    path: Option<String>,
    /// Retain the `.epub` export in the workspace as a `derived` `source-revision`.
    #[arg(long)]
    retain_epub: bool,
}

pub(crate) fn run(args: &Args) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let source_pin = parse_source_pin(&args.source)?;
    let result = export_source(
        &args.root,
        &args.actor,
        &scope,
        source_pin,
        options_from_args(args),
    )?;
    crate::print_json(&result)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn options_from_args(args: &Args) -> Options<'_> {
    Options {
        format: args.format,
        backend: args.backend,
        out: args.out.as_deref(),
        allow_network: args.allow_network,
        source_url: args.source_url.as_deref(),
        title: args.title.as_deref(),
        path: args.path.as_deref(),
        retain_epub: args.retain_epub,
    }
}

pub(crate) struct Options<'a> {
    pub format: Format,
    pub backend: Backend,
    pub out: Option<&'a std::path::Path>,
    pub allow_network: bool,
    pub source_url: Option<&'a str>,
    pub title: Option<&'a str>,
    pub path: Option<&'a str>,
    pub retain_epub: bool,
}

pub(crate) fn export_source(
    root: &std::path::Path,
    actor: &str,
    scope: &mneme_core::ScopeId,
    source_pin: mneme_core::SourcePin,
    options: Options<'_>,
) -> Result<serde_json::Value, crate::CliError> {
    let vault = mneme_desktop::notes::Vault::open(root, actor, scope.clone());
    let pdf_bytes = vault.page_original(source_pin).map_err(super::failure)?;
    if !pdf_bytes.starts_with(b"%PDF-") {
        return Err(crate::CliError::Message(
            "source is not an application/pdf page original".to_owned(),
        ));
    }
    let pdf_sha256 = mneme_recall::inference::input_digest(&pdf_bytes);

    let extracted = extract_ir(
        &pdf_bytes,
        options.backend,
        options.allow_network,
        options.source_url,
        options.title,
    )?;

    let derivation = mneme_core::DerivedAcquisition::new(
        source_pin,
        extracted.backend.as_str(),
        &extracted.backend_version,
    )
    .map_err(|message| crate::CliError::Message(message.to_owned()))?;

    let slug = slug_or_fallback(&extracted.ir.title, source_pin);
    let adoc_path = options
        .path
        .map(str::to_owned)
        .unwrap_or_else(|| format!("derived/{slug}.adoc"));
    if !adoc_path.ends_with(".adoc") {
        return Err(crate::CliError::Message(
            "--path for derived AsciiDoc must end with .adoc".to_owned(),
        ));
    }

    let context = ExportContext {
        root,
        actor,
        scope,
        source_pin,
        extracted: &extracted,
        derivation: &derivation,
        slug: &slug,
        out: options.out,
        retain_epub: options.retain_epub,
        pdf_sha256: &pdf_sha256,
    };
    debug_assert!(pdf_bytes.starts_with(b"%PDF-"));
    debug_assert!(adoc_path.ends_with(".adoc"));
    let adoc_json = if matches!(options.format, Format::Adoc | Format::Both) {
        export_adoc(&context, &adoc_path)?
    } else {
        serde_json::Value::Null
    };

    let epub_json = if matches!(options.format, Format::Epub | Format::Both) {
        export_epub(&context)?
    } else {
        serde_json::Value::Null
    };

    Ok(serde_json::json!({
        "source": format!("{}/{}", source_pin.source().to_hex(), source_pin.revision().to_hex()),
        "source-sha256": &pdf_sha256,
        "backend": &extracted.backend,
        "backend-version": &extracted.backend_version,
        "title": &extracted.ir.title,
        "adoc": adoc_json,
        "epub": epub_json,
        "original-preserved": true,
    }))
}

struct ExportContext<'a> {
    root: &'a std::path::Path,
    actor: &'a str,
    scope: &'a mneme_core::ScopeId,
    source_pin: mneme_core::SourcePin,
    extracted: &'a Extracted,
    derivation: &'a mneme_core::DerivedAcquisition,
    slug: &'a str,
    out: Option<&'a std::path::Path>,
    retain_epub: bool,
    pdf_sha256: &'a str,
}

fn export_adoc(
    context: &ExportContext<'_>,
    adoc_path: &str,
) -> Result<serde_json::Value, crate::CliError> {
    let adoc_text = render_asciidoc(
        &context.extracted.ir,
        context.source_pin,
        context.pdf_sha256,
        context.derivation,
    );
    let mut workspace = mneme_store::Workspace::open(context.root, crate::workspace_config())
        .map_err(super::failure)?;
    let base_revision = workspace.current_revision().map_err(super::failure)?;
    let idempotency_key = format!(
        "pages-convert-adoc:{}:{}:{}:{}:{}",
        context.source_pin.source().to_hex(),
        context.source_pin.revision().to_hex(),
        context.extracted.backend,
        context.extracted.backend_version,
        adoc_path
    );
    let request = mneme_doc::ImportRequest {
        actor: context.actor.to_owned(),
        scope: context.scope.clone(),
        base_revision,
        idempotency_key,
        document_id: None,
        path: adoc_path.to_owned(),
        title: Some(context.extracted.ir.title.clone()),
        policy: mneme_doc::DocumentPolicy {
            allowed_roots: vec![String::new()],
            max_depth: 8,
            max_inputs: 64,
            max_total_source_bytes: 4 * 1024 * 1024,
            max_expanded_bytes: 8 * 1024 * 1024,
            max_time_ms: 1_000,
        },
        render_config: mneme_doc::RenderConfig {
            version: "mneme-preview/v1".to_owned(),
            include_entity_metadata: true,
            max_output_bytes: 8 * 1024 * 1024,
            max_time_ms: 1_000,
        },
    };
    let saved = mneme_doc::Documents::new(&mut workspace)
        .save_derived_source(request, adoc_text.as_bytes(), context.derivation)
        .map_err(super::failure)?;

    let out_path = if let Some(out_dir) = context.out {
        let file_path = out_dir.join(format!("{}.adoc", context.slug));
        write_export_file(&file_path, adoc_text.as_bytes())?;
        Some(file_path)
    } else {
        None
    };

    debug_assert!(adoc_text.starts_with("= "));
    debug_assert_eq!(saved.path, adoc_path);
    Ok(serde_json::json!({
        "document": saved.document_id.to_hex(),
        "source": format!("{}/{}", saved.source.source.to_hex(), saved.source.revision.to_hex()),
        "path": saved.path,
        "bytes": adoc_text.len(),
        "out-path": out_path,
    }))
}

fn export_epub(context: &ExportContext<'_>) -> Result<serde_json::Value, crate::CliError> {
    let book_id = format!(
        "urn:mneme:pages:{}:{}",
        context.source_pin.source().to_hex(),
        context.source_pin.revision().to_hex()
    );
    let epub_bytes = super::epub::build_epub3(&context.extracted.ir, &book_id)
        .map_err(crate::CliError::Message)?;
    let epub_sha256 = mneme_recall::inference::input_digest(&epub_bytes);

    let out_path = if let Some(out_dir) = context.out {
        let file_path = out_dir.join(format!("{}.epub", context.slug));
        write_export_file(&file_path, &epub_bytes)?;
        Some(file_path)
    } else {
        None
    };

    let retained_pin = if context.retain_epub || context.out.is_none() {
        let pin = retain_derived_epub(context, &epub_bytes)?;
        Some(format!(
            "{}/{}",
            pin.source().to_hex(),
            pin.revision().to_hex()
        ))
    } else {
        None
    };

    debug_assert!(epub_bytes.starts_with(b"PK\x03\x04"));
    debug_assert_eq!(epub_sha256.len(), 64);
    Ok(serde_json::json!({
        "bytes": epub_bytes.len(),
        "sha256": epub_sha256,
        "out-path": out_path,
        "source": retained_pin,
    }))
}
fn derived_id_bytes(seed: &str) -> [u8; 16] {
    use sha2::Digest as _;
    let digest = sha2::Sha256::digest(seed.as_bytes());
    let mut out = [0_u8; 16];
    out.copy_from_slice(&digest[..16]);
    out
}

fn retain_derived_epub(
    context: &ExportContext<'_>,
    epub_bytes: &[u8],
) -> Result<mneme_core::SourcePin, crate::CliError> {
    let seed = format!(
        "pages-convert-epub:{}:{}:{}:{}",
        context.source_pin.source().to_hex(),
        context.source_pin.revision().to_hex(),
        context.derivation.backend().as_str(),
        context.derivation.backend_version(),
    );
    let record_id = mneme_core::RecordId::from_bytes(derived_id_bytes(&format!("record:{seed}")));
    let revision_id =
        mneme_core::RevisionId::from_bytes(derived_id_bytes(&format!("revision:{seed}")));
    let hint = format!("derived/{}.epub", context.slug);
    let (draft, blob) = mneme_memory::build_derived_source(
        record_id,
        revision_id,
        context.scope,
        mneme_memory::SourceOptions {
            bytes: epub_bytes,
            media_type: "application/epub+zip",
            entity: None,
            path_hint: Some(&hint),
        },
        context.derivation,
    )
    .map_err(super::failure)?;
    debug_assert_eq!(draft.record_id, record_id);
    debug_assert_eq!(draft.revision_id, revision_id);
    let mut workspace = mneme_store::Workspace::open(context.root, crate::workspace_config())
        .map_err(super::failure)?;
    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
            actor: context.actor.to_owned(),
            scope: context.scope.clone(),
            idempotency_key: seed,
            records: vec![draft],
            source_blobs: vec![blob],
            publications: Vec::new(),
        })
        .map_err(super::failure)?;
    Ok(mneme_core::SourcePin::new(record_id, revision_id))
}

fn write_export_file(path: &std::path::Path, bytes: &[u8]) -> Result<(), crate::CliError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(super::failure)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).map_err(super::failure)?;
    std::fs::rename(&tmp, path).map_err(super::failure)
}

fn parse_source_pin(named: &str) -> Result<mneme_core::SourcePin, crate::CliError> {
    let target = named
        .strip_prefix("mneme-pages:")
        .or_else(|| named.strip_prefix("mneme-image:"))
        .unwrap_or(named);
    let (source, revision) = target
        .split_once('/')
        .or_else(|| target.split_once('@'))
        .ok_or_else(|| {
            crate::CliError::Message(
                "source must be SOURCE/REVISION, SOURCE@REVISION, or mneme-pages:SOURCE/REVISION"
                    .to_owned(),
            )
        })?;
    canonical_source_pin(SourcePinParts { source, revision })
}

struct SourcePinParts<'a> {
    source: &'a str,
    revision: &'a str,
}

fn canonical_source_pin(
    parts: SourcePinParts<'_>,
) -> Result<mneme_core::SourcePin, crate::CliError> {
    let record = mneme_core::RecordId::from_hex(parts.source)
        .map_err(|message| crate::CliError::Message(message.to_owned()))?;
    let revision_id = mneme_core::RevisionId::from_hex(parts.revision)
        .map_err(|message| crate::CliError::Message(message.to_owned()))?;
    if parts.source != record.to_hex() || parts.revision != revision_id.to_hex() {
        return Err(crate::CliError::Message(
            "source IDs must be canonical lowercase hexadecimal".to_owned(),
        ));
    }
    Ok(mneme_core::SourcePin::new(record, revision_id))
}

struct Extracted {
    ir: super::epub::IrDocument,
    backend: String,
    backend_version: String,
}

fn extract_ir(
    pdf_bytes: &[u8],
    backend: Backend,
    allow_network: bool,
    source_url: Option<&str>,
    title_override: Option<&str>,
) -> Result<Extracted, crate::CliError> {
    match backend {
        Backend::ArxivHtml => extract_requested_arxiv(allow_network, source_url, title_override),
        Backend::Pdftotext => extract_via_pdftotext(pdf_bytes, source_url, title_override),
        Backend::OcriaNano => Err(crate::CliError::Message(
            "OCR backend 'ocria-nano' is not configured; run 'mneme pages recognize' or configure OCRia-nano-1"
                .to_owned(),
        )),
        Backend::UnlimitedOcr => Err(crate::CliError::Message(
            "OCR backend 'unlimited-ocr' is not configured; run 'mneme pages recognize' or configure Unlimited-OCR"
                .to_owned(),
        )),
        Backend::Auto => extract_auto(pdf_bytes, allow_network, source_url, title_override),
    }
}

fn extract_requested_arxiv(
    allow_network: bool,
    source_url: Option<&str>,
    title_override: Option<&str>,
) -> Result<Extracted, crate::CliError> {
    if !allow_network {
        return Err(crate::CliError::Message(
            "arxiv-html backend requires --allow-network".to_owned(),
        ));
    }
    let arxiv_id = source_url.and_then(extract_arxiv_id).ok_or_else(|| {
        crate::CliError::Message(
            "arxiv-html backend requires an arXiv ID via --source-url".to_owned(),
        )
    })?;
    extract_via_arxiv_html(&arxiv_id, title_override)
}

fn extract_auto(
    pdf_bytes: &[u8],
    allow_network: bool,
    source_url: Option<&str>,
    title_override: Option<&str>,
) -> Result<Extracted, crate::CliError> {
    if allow_network
        && let Some(arxiv_id) = source_url.and_then(extract_arxiv_id)
        && let Ok(extracted) = extract_via_arxiv_html(&arxiv_id, title_override)
    {
        return Ok(extracted);
    }
    extract_via_pdftotext(pdf_bytes, source_url, title_override)
}

fn extract_via_pdftotext(
    pdf_bytes: &[u8],
    source_url: Option<&str>,
    title_override: Option<&str>,
) -> Result<Extracted, crate::CliError> {
    let pdftotext = find_executable("pdftotext").ok_or_else(|| {
        crate::CliError::Message(
            "pdftotext executable not found in PATH; cannot extract local PDF text".to_owned(),
        )
    })?;
    let pdfinfo = find_executable("pdfinfo");

    let scratch = tempfile::Builder::new()
        .prefix("mneme-pages-convert-")
        .tempdir()
        .map_err(super::failure)?;
    let input_path = scratch.path().join("input.pdf");
    std::fs::write(&input_path, pdf_bytes).map_err(super::failure)?;

    let version = tool_version(&pdftotext, scratch.path()).unwrap_or_else(|| "unknown".to_owned());

    let (meta_title, meta_author) = if let Some(pdfinfo_path) = pdfinfo.as_deref() {
        let args = [
            std::ffi::OsString::from("-isodates"),
            input_path.as_os_str().to_os_string(),
        ];
        match run_bounded_tool(pdfinfo_path, &args, scratch.path(), MAX_INFO_BYTES) {
            Ok(out) => parse_pdfinfo_metadata(&String::from_utf8_lossy(&out)),
            Err(_) => (None, Vec::new()),
        }
    } else {
        (None, Vec::new())
    };

    let args = [
        std::ffi::OsString::from("-enc"),
        std::ffi::OsString::from("UTF-8"),
        input_path.as_os_str().to_os_string(),
        std::ffi::OsString::from("-"),
    ];
    let raw_bytes = run_bounded_tool(&pdftotext, &args, scratch.path(), MAX_TEXT_BYTES)
        .map_err(crate::CliError::Message)?;
    let raw_text = String::from_utf8_lossy(&raw_bytes);
    if raw_text.trim().is_empty() {
        return Err(crate::CliError::Message(
            "pdftotext extracted no text (empty or scanned PDF); use --backend ocria-nano, --backend unlimited-ocr, or 'mneme pages recognize'"
                .to_owned(),
        ));
    }

    let ir = parse_pdftotext_to_ir(
        &raw_text,
        title_override,
        meta_title.as_deref(),
        meta_author,
        source_url,
    );
    Ok(Extracted {
        ir,
        backend: "pdftotext".to_owned(),
        backend_version: version,
    })
}

fn extract_via_arxiv_html(
    arxiv_id: &str,
    title_override: Option<&str>,
) -> Result<Extracted, crate::CliError> {
    let curl = find_executable("curl").ok_or_else(|| {
        crate::CliError::Message("curl executable not found in PATH for arxiv-html".to_owned())
    })?;
    let url = format!("https://arxiv.org/html/{arxiv_id}");
    let scratch = tempfile::Builder::new()
        .prefix("mneme-arxiv-html-")
        .tempdir()
        .map_err(super::failure)?;
    let args = [
        std::ffi::OsString::from("--fail"),
        std::ffi::OsString::from("--location"),
        std::ffi::OsString::from("--silent"),
        std::ffi::OsString::from("--show-error"),
        std::ffi::OsString::from("--max-time"),
        std::ffi::OsString::from("30"),
        std::ffi::OsString::from("--max-filesize"),
        std::ffi::OsString::from(MAX_HTML_BYTES.to_string()),
        std::ffi::OsString::from(&url),
    ];
    let html_bytes = run_bounded_tool(&curl, &args, scratch.path(), MAX_HTML_BYTES)
        .map_err(crate::CliError::Message)?;
    let html = String::from_utf8_lossy(&html_bytes);
    let mut ir = parse_arxiv_html_to_ir(&html, arxiv_id, &url);
    if let Some(title) = title_override {
        ir.title = title.trim().to_owned();
    }
    Ok(Extracted {
        ir,
        backend: "arxiv-html".to_owned(),
        backend_version: "arxiv-html5-v1".to_owned(),
    })
}

fn find_executable(name: &str) -> Option<std::path::PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn tool_version(exe: &std::path::Path, dir: &std::path::Path) -> Option<String> {
    let args = [std::ffi::OsString::from("-v")];
    let mut cmd = std::process::Command::new(exe);
    cmd.args(&args)
        .current_dir(dir)
        .env_clear()
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let output = cmd.output().ok()?;
    first_version_token(&output.stdout, &output.stderr)
}

fn first_version_token(stdout: &[u8], stderr: &[u8]) -> Option<String> {
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(stdout),
        String::from_utf8_lossy(stderr)
    );
    combined.lines().find_map(version_token_in_line)
}

fn version_token_in_line(line: &str) -> Option<String> {
    line.split_whitespace()
        .find(|word| word.chars().next().is_some_and(|c| c.is_ascii_digit()) && word.contains('.'))
        .map(|word| word.trim_end_matches(',').to_owned())
}

#[allow(unknown_lints, ambient_clock)] // subprocess execution enforces a wall-clock timeout boundary
fn monotonic_now() -> std::time::Instant {
    std::time::Instant::now()
}

fn run_bounded_tool(
    exe: &std::path::Path,
    args: &[std::ffi::OsString],
    dir: &std::path::Path,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let mut child = std::process::Command::new(exe)
        .args(args)
        .current_dir(dir)
        .env_clear()
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("failed to spawn {}: {error}", exe.display()))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "missing stdout pipe".to_owned())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "missing stderr pipe".to_owned())?;

    let out_handle = std::thread::spawn(move || read_bounded(stdout, max_bytes));
    let err_handle = std::thread::spawn(move || read_bounded(stderr, 64 * 1024));

    let deadline = monotonic_now() + std::time::Duration::from_secs(MAX_TOOL_SECONDS);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if monotonic_now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "{} exceeded {MAX_TOOL_SECONDS}s timeout",
                        exe.display()
                    ));
                }
                std::thread::sleep(POLL_INTERVAL);
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("wait error for {}: {error}", exe.display()));
            }
        }
    };

    let out_bytes = out_handle
        .join()
        .map_err(|_| "stdout reader thread panicked".to_owned())??;
    let err_bytes = err_handle
        .join()
        .map_err(|_| "stderr reader thread panicked".to_owned())??;

    if !status.success() {
        let diag = String::from_utf8_lossy(&err_bytes);
        return Err(format!(
            "{} exited with {}: {}",
            exe.display(),
            status,
            diag.trim()
        ));
    }
    Ok(out_bytes)
}

fn read_bounded<R: std::io::Read>(mut reader: R, max_bytes: usize) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(&mut reader, max_bytes.saturating_add(1) as u64),
        &mut buf,
    )
    .map_err(|error| error.to_string())?;
    if buf.len() > max_bytes {
        return Err(format!("tool output exceeded {max_bytes} bytes"));
    }
    Ok(buf)
}

/// Determine the positive page count of a PDF payload via `pdfinfo`, falling
/// back to lightweight PDF structure inspection when `pdfinfo` is unavailable
/// or the payload is a minimal synthetic `%PDF-` fixture.
pub(crate) fn pdf_page_count(pdf_bytes: &[u8]) -> Result<u32, String> {
    if !pdf_bytes.starts_with(b"%PDF-") {
        return Err("input is not a valid PDF (missing %PDF- header)".to_owned());
    }
    if let Some(pages) = pdfinfo_page_count(pdf_bytes)? {
        return Ok(pages);
    }
    Ok(estimate_pdf_page_count(pdf_bytes).max(1))
}

fn pdfinfo_page_count(pdf_bytes: &[u8]) -> Result<Option<u32>, String> {
    let Some(info) = run_pdfinfo(pdf_bytes) else {
        return Ok(None);
    };
    parse_pdfinfo_page_count(&info)
}

fn run_pdfinfo(pdf_bytes: &[u8]) -> Option<String> {
    let pdfinfo_path = find_executable("pdfinfo")?;
    let scratch = tempfile::Builder::new()
        .prefix("mneme-pdf-info-")
        .tempdir()
        .ok()?;
    let input_path = scratch.path().join("input.pdf");
    if std::fs::write(&input_path, pdf_bytes).is_err() {
        return None;
    }
    let args = [
        std::ffi::OsString::from("-isodates"),
        input_path.as_os_str().to_os_string(),
    ];
    let out = run_bounded_tool(&pdfinfo_path, &args, scratch.path(), MAX_INFO_BYTES).ok()?;
    Some(String::from_utf8_lossy(&out).into_owned())
}

fn parse_pdfinfo_page_count(info: &str) -> Result<Option<u32>, String> {
    let mut count = None;
    for line in info.lines() {
        if let Some(encryption) = line.strip_prefix("Encrypted:")
            && !encryption.trim_start().starts_with("no")
        {
            return Err("encrypted PDFs are not admitted".to_owned());
        }
        if let Some(pages) = line.strip_prefix("Pages:")
            && let Ok(parsed) = pages.trim().parse::<u32>()
            && parsed >= 1
        {
            count = Some(parsed);
        }
    }
    Ok(count)
}

fn estimate_pdf_page_count(pdf_bytes: &[u8]) -> u32 {
    let text = String::from_utf8_lossy(pdf_bytes);
    let mut page_objects = 0_u32;
    let mut rest = text.as_ref();
    while let Some(pos) = rest.find("/Type") {
        let after_type = rest[pos.saturating_add("/Type".len())..].trim_start();
        if let Some(after_page) = after_type.strip_prefix("/Page") {
            let is_pages_node = after_page
                .as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_alphanumeric());
            if !is_pages_node {
                page_objects = page_objects.saturating_add(1);
            }
        }
        rest = &rest[pos.saturating_add("/Type".len())..];
    }
    if page_objects > 0 {
        return page_objects;
    }
    1
}

fn parse_pdfinfo_metadata(info: &str) -> (Option<String>, Vec<String>) {
    let title = info
        .lines()
        .filter_map(|line| line.strip_prefix("Title:"))
        .map(str::trim)
        .rfind(|value| !value.is_empty())
        .map(str::to_owned);
    let authors = info
        .lines()
        .filter_map(|line| line.strip_prefix("Author:"))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect();
    (title, authors)
}

fn parse_pdftotext_to_ir(
    raw_text: &str,
    title_override: Option<&str>,
    meta_title: Option<&str>,
    authors: Vec<String>,
    source_url: Option<&str>,
) -> super::epub::IrDocument {
    let normalized = normalize_hyphenation_and_whitespace(raw_text);

    // Prefer explicit override, then PDF /Title metadata, then first non-empty body line.
    let first_line = normalized
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("Untitled PDF");
    let title = title_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| meta_title.map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or(first_line)
        .to_owned();

    let mut sections: Vec<super::epub::IrSection> = Vec::new();
    let mut current_heading = "Document".to_owned();
    let mut current_blocks: Vec<super::epub::IrBlock> = Vec::new();
    let mut paragraph_buf = String::new();

    for line in normalized.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush_paragraph(&mut paragraph_buf, &mut current_blocks);
            continue;
        }
        if is_heading_candidate(trimmed) {
            flush_paragraph(&mut paragraph_buf, &mut current_blocks);
            if !current_blocks.is_empty() {
                push_section(
                    &mut sections,
                    std::mem::take(&mut current_heading),
                    2,
                    std::mem::take(&mut current_blocks),
                );
            }
            current_heading.clear();
            current_heading.push_str(trimmed);
        } else {
            if !paragraph_buf.is_empty() {
                paragraph_buf.push(' ');
            }
            paragraph_buf.push_str(trimmed);
        }
    }
    flush_paragraph(&mut paragraph_buf, &mut current_blocks);
    if !current_blocks.is_empty() || sections.is_empty() {
        push_section(&mut sections, current_heading, 2, current_blocks);
    }

    super::epub::IrDocument {
        title,
        authors,
        abstract_text: None,
        sections,
        source_url: source_url.map(str::to_owned),
    }
}

fn push_section(
    sections: &mut Vec<super::epub::IrSection>,
    heading: String,
    level: u8,
    blocks: Vec<super::epub::IrBlock>,
) {
    let id = make_section_id(&heading, sections.len());
    sections.push(super::epub::IrSection {
        id,
        heading,
        level,
        blocks,
    });
}

fn flush_paragraph(buf: &mut String, blocks: &mut Vec<super::epub::IrBlock>) {
    let trimmed = buf.trim();
    if !trimmed.is_empty() {
        blocks.push(super::epub::IrBlock {
            kind: super::epub::IrBlockKind::Paragraph,
            text: trimmed.to_owned(),
        });
    }
    buf.clear();
}

fn is_heading_candidate(line: &str) -> bool {
    if line.len() > 90 || line.ends_with('.') || line.ends_with(',') {
        return false;
    }
    let lower = line.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "abstract" | "introduction" | "conclusion" | "conclusions" | "references" | "appendix"
    ) {
        return true;
    }
    // Numbered section heading like "1. Introduction" or "2 Methods"
    is_numbered_heading(line)
}

fn is_numbered_heading(line: &str) -> bool {
    let Some((prefix, rest)) = line.split_once(' ') else {
        return false;
    };
    !rest.is_empty()
        && prefix
            .trim_end_matches('.')
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}

fn normalize_hyphenation_and_whitespace(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let cleaned = input.replace('\r', "");
    let lines: Vec<&str> = cleaned.split('\n').collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim_end();
        if let Some(stem) = line.strip_suffix('-')
            && is_hyphenated_continuation(stem, &lines, i)
        {
            let next = lines[i.saturating_add(1)].trim_start();
            if next.chars().next().is_some_and(char::is_lowercase) {
                out.push_str(stem);
                out.push_str(next);
                out.push('\n');
                i = i.saturating_add(2);
                continue;
            }
        }
        out.push_str(line);
        out.push('\n');
        i = i.saturating_add(1);
    }
    out
}

fn is_hyphenated_continuation(stem: &str, lines: &[&str], index: usize) -> bool {
    !stem.is_empty()
        && stem.chars().last().is_some_and(char::is_alphabetic)
        && index.saturating_add(1) < lines.len()
}

pub(crate) fn extract_arxiv_id(input: &str) -> Option<String> {
    for marker in [
        "arxiv.org/html/",
        "arxiv.org/abs/",
        "arxiv.org/pdf/",
        "arXiv:",
    ] {
        if let Some(pos) = input.find(marker)
            && let Some(id) = arxiv_id_from(input, pos.saturating_add(marker.len()))
        {
            return Some(id);
        }
    }
    None
}

fn arxiv_id_from(input: &str, start: usize) -> Option<String> {
    let rest = &input[start..];
    let id: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '/')
        .collect();
    let id = id.trim_end_matches(".pdf");
    if id.is_empty() {
        None
    } else {
        Some(id.to_owned())
    }
}

/// Parse arXiv HTML5 into `IrDocument`, preserving `<math alttext="...">` and
/// `<annotation encoding="application/x-tex">` as AsciiDoc/TeX math rather than stripping `<math>`.
pub(crate) fn parse_arxiv_html_to_ir(
    html: &str,
    arxiv_id: &str,
    url: &str,
) -> super::epub::IrDocument {
    let title = extract_tag_text_preserving_math(html, "<h1", "</h1>")
        .or_else(|| extract_tag_text_preserving_math(html, "<title", "</title>"))
        .map(|s| collapse_ws(&s))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("arXiv:{arxiv_id}"));

    let abstract_text = extract_class_section(html, "ltx_abstract")
        .map(|s| collapse_ws(&strip_tags_preserving_math(s)))
        .filter(|s| !s.is_empty());

    let mut sections = Vec::new();
    let mut pos = 0;
    while let Some(h2_start) = find_next_heading(html, pos) {
        let (tag_end, level, close_tag) = h2_start;
        let Some(content_start) = html[tag_end..].find('>') else {
            break;
        };
        let content_abs = tag_end.saturating_add(content_start).saturating_add(1);
        let Some(close_rel) = html[content_abs..].find(close_tag) else {
            break;
        };
        let heading_raw = &html[content_abs..content_abs.saturating_add(close_rel)];
        let heading = collapse_ws(&strip_tags_preserving_math(heading_raw));
        let body_start = content_abs
            .saturating_add(close_rel)
            .saturating_add(close_tag.len());
        let next_pos = find_next_heading(html, body_start)
            .map(|(idx, _, _)| idx)
            .unwrap_or(html.len());
        let body_html = &html[body_start..next_pos];
        let blocks = extract_html_blocks(body_html);
        if !heading.is_empty() {
            push_section(&mut sections, heading, level, blocks);
        }
        pos = next_pos;
    }

    if sections.is_empty() {
        let blocks = extract_html_blocks(html);
        sections.push(super::epub::IrSection {
            id: "document".to_owned(),
            heading: "Document".to_owned(),
            level: 2,
            blocks,
        });
    }

    super::epub::IrDocument {
        title,
        authors: Vec::new(),
        abstract_text,
        sections,
        source_url: Some(url.to_owned()),
    }
}

fn find_next_heading(html: &str, from: usize) -> Option<(usize, u8, &'static str)> {
    let slice = &html[from..];
    let h2 = slice
        .find("<h2")
        .map(|i| (from.saturating_add(i), 2_u8, "</h2>"));
    let h3 = slice
        .find("<h3")
        .map(|i| (from.saturating_add(i), 3_u8, "</h3>"));
    [h2, h3]
        .into_iter()
        .flatten()
        .min_by_key(|(idx, _, _)| *idx)
}

fn extract_tag_text_preserving_math(
    html: &str,
    open_prefix: &str,
    close_tag: &str,
) -> Option<String> {
    let start = html.find(open_prefix)?;
    let open_end = html[start..]
        .find('>')?
        .saturating_add(start)
        .saturating_add(1);
    let close = html[open_end..].find(close_tag)?.saturating_add(open_end);
    Some(strip_tags_preserving_math(&html[open_end..close]))
}

fn extract_class_section<'a>(html: &'a str, class_name: &str) -> Option<&'a str> {
    let idx = html.find(class_name)?;
    let start = html[idx..].find('>')?.saturating_add(idx).saturating_add(1);
    let end = html[start..]
        .find("</div")
        .or_else(|| html[start..].find("</section"))
        .map(|off| start.saturating_add(off))
        .unwrap_or(html.len());
    Some(&html[start..end])
}

fn extract_html_blocks(html: &str) -> Vec<super::epub::IrBlock> {
    let mut blocks = Vec::new();
    let mut pos = 0;
    while let Some(p_rel) = html[pos..].find("<p") {
        let p_start = pos.saturating_add(p_rel);
        let Some(open_end_rel) = html[p_start..].find('>') else {
            break;
        };
        let content_start = p_start.saturating_add(open_end_rel).saturating_add(1);
        let close_rel = html[content_start..]
            .find("</p>")
            .unwrap_or(html.len().saturating_sub(content_start));
        let text = collapse_ws(&strip_tags_preserving_math(
            &html[content_start..content_start.saturating_add(close_rel)],
        ));
        push_paragraph(&mut blocks, text);
        pos = content_start.saturating_add(close_rel);
    }
    blocks
}

fn push_paragraph(blocks: &mut Vec<super::epub::IrBlock>, text: String) {
    if !text.is_empty() {
        blocks.push(super::epub::IrBlock {
            kind: super::epub::IrBlockKind::Paragraph,
            text,
        });
    }
}

/// Strip HTML tags while preserving `<math alttext="...">` or
/// `<annotation encoding="application/x-tex">...</annotation>` as `stem:[...]`.
pub(crate) fn strip_tags_preserving_math(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut pos = 0;
    while pos < html.len() {
        let Some(lt_rel) = html[pos..].find('<') else {
            out.push_str(&decode_html_entities(&html[pos..]));
            break;
        };
        out.push_str(&decode_html_entities(
            &html[pos..pos.saturating_add(lt_rel)],
        ));
        let tag_start = pos.saturating_add(lt_rel);
        if html[tag_start..].starts_with("<math")
            && let Some(math_close_rel) = html[tag_start..].find("</math>")
        {
            let math_end = tag_start
                .saturating_add(math_close_rel)
                .saturating_add("</math>".len());
            let math_fragment = &html[tag_start..math_end];
            if let Some(tex) = extract_math_tex(math_fragment) {
                out.push_str("stem:[");
                out.push_str(&tex);
                out.push(']');
            }
            pos = math_end;
            continue;
        }
        let Some(gt_rel) = html[tag_start..].find('>') else {
            break;
        };
        pos = tag_start.saturating_add(gt_rel).saturating_add(1);
    }
    out
}

fn extract_math_tex(math_fragment: &str) -> Option<String> {
    if let Some(tag_end) = math_fragment.find('>') {
        let open_tag = &math_fragment[..tag_end];
        if let Some(alt) = extract_attr(open_tag, "alttext") {
            let trimmed = decode_html_entities(alt.trim());
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    if let Some(ann_start) = math_fragment.find("application/x-tex")
        && let Some(gt) = math_fragment[ann_start..].find('>')
    {
        let content_start = ann_start.saturating_add(gt).saturating_add(1);
        if let Some(end) = math_fragment[content_start..].find("</annotation>") {
            let tex = decode_html_entities(
                math_fragment[content_start..content_start.saturating_add(end)].trim(),
            );
            if !tex.is_empty() {
                return Some(tex);
            }
        }
    }
    None
}

fn extract_attr<'a>(tag: &'a str, attr: &str) -> Option<&'a str> {
    let needle = format!("{attr}=\"");
    if let Some(start) = tag.find(&needle) {
        let val_start = start.saturating_add(needle.len());
        let end = tag[val_start..].find('"')?;
        return Some(&tag[val_start..val_start.saturating_add(end)]);
    }
    None
}

fn decode_html_entities(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
}

fn collapse_ws(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn render_asciidoc(
    doc: &super::epub::IrDocument,
    source_pin: mneme_core::SourcePin,
    pdf_sha256: &str,
    derivation: &mneme_core::DerivedAcquisition,
) -> String {
    let mut out = String::new();
    out.push_str(&format!("= {}\n", sanitize_single_line(&doc.title)));
    if !doc.authors.is_empty() {
        out.push_str(&format!(
            "{}\n",
            sanitize_single_line(&doc.authors.join("; "))
        ));
    }
    out.push_str(":stem: latexmath\n");
    out.push_str(&format!(":source_pdf_digest: {pdf_sha256}\n"));
    out.push_str(&format!(
        ":source_revision: {}@{}\n",
        source_pin.source().to_hex(),
        source_pin.revision().to_hex()
    ));
    out.push_str(&format!(
        ":conversion_backend: {}\n",
        derivation.backend().as_str()
    ));
    out.push_str(&format!(
        ":conversion_backend_version: {}\n",
        sanitize_single_line(derivation.backend_version())
    ));
    if let Some(url) = &doc.source_url {
        out.push_str(&format!(":source_url: {}\n", sanitize_single_line(url)));
    }
    out.push('\n');

    if let Some(abs) = &doc.abstract_text {
        out.push_str("== Abstract\n\n");
        out.push_str(abs);
        out.push_str("\n\n");
    }

    for section in &doc.sections {
        let eqs = "=".repeat(usize::from(section.level.clamp(2, 5)));
        out.push_str(&format!(
            "[[{}]]\n{eqs} {}\n\n",
            section.id,
            sanitize_single_line(&section.heading)
        ));
        for block in &section.blocks {
            out.push_str(block.kind.asciidoc_prefix());
            out.push_str(&block.text);
            out.push_str(block.kind.asciidoc_suffix());
        }
    }
    debug_assert!(out.starts_with("= "));
    debug_assert!(out.ends_with('\n'));
    out
}

fn sanitize_single_line(input: &str) -> String {
    input
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

fn make_section_id(heading: &str, index: usize) -> String {
    let base = mneme_notes::linking::slug(heading);
    if base.is_empty() {
        format!("section-{index}")
    } else {
        format!("{base}-{index}")
    }
}

fn slug_or_fallback(title: &str, pin: mneme_core::SourcePin) -> String {
    let slug = mneme_notes::linking::slug(title);
    if slug.is_empty() {
        format!("pdf-{}", &pin.source().to_hex()[..12])
    } else {
        slug
    }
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

    use super::*;

    #[test]
    fn arxiv_html_parser_preserves_math_alttext_and_annotations() {
        let html = r#"
        <html><head><title>ScholarCatalyst</title></head>
        <body>
          <h1 class="ltx_title">Scholar<math alttext="\mathcal{C}"><mi>C</mi></math>atalyst</h1>
          <div class="ltx_abstract"><p>We prove <math><semantics><mi>x</mi><annotation encoding="application/x-tex">x^2 + y^2 = z^2</annotation></semantics></math>.</p></div>
          <h2>1 Introduction</h2>
          <p>Inline math <math alttext="\alpha + \beta"><mi>a</mi></math> is kept.</p>
        </body></html>"#;
        let ir = parse_arxiv_html_to_ir(html, "2610.02202", "https://arxiv.org/html/2610.02202");
        assert!(
            ir.title.contains(r"stem:[\mathcal{C}]"),
            "title: {}",
            ir.title
        );
        let abs = ir.abstract_text.as_deref().expect("abstract");
        assert!(abs.contains("stem:[x^2 + y^2 = z^2]"), "abstract: {abs}");
        assert_eq!(ir.sections.len(), 1);
        assert_eq!(ir.sections[0].heading, "1 Introduction");
        assert_eq!(
            ir.sections[0].blocks,
            vec![crate::pagescmd::epub::IrBlock {
                kind: crate::pagescmd::epub::IrBlockKind::Paragraph,
                text: r"Inline math stem:[\alpha + \beta] is kept.".to_owned(),
            }]
        );
    }

    #[test]
    fn pdftotext_ir_prefers_pdfinfo_title_over_first_line() {
        let raw = "TECHNICAL REPORT\n\n1. Introduction\nThis is a hyphen-\nated word.\n";
        let ir = parse_pdftotext_to_ir(
            raw,
            None,
            Some("Actual Paper Title"),
            vec!["Jane Doe".to_owned()],
            None,
        );
        assert_eq!(ir.title, "Actual Paper Title");
        assert_eq!(ir.authors, vec!["Jane Doe".to_owned()]);
        assert_eq!(ir.sections.len(), 2);
        assert_eq!(ir.sections[1].heading, "1. Introduction");
        assert_eq!(
            ir.sections[1].blocks[0],
            crate::pagescmd::epub::IrBlock {
                kind: crate::pagescmd::epub::IrBlockKind::Paragraph,
                text: "This is a hyphenated word.".to_owned(),
            }
        );
    }
}

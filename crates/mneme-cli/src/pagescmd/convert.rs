//! Convert retained PDFs into searchable AsciiDoc companions and EPUB 3 exports.

mod html;
mod identity;
mod pdf;
mod worker;

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Format {
    Adoc,
    Epub,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
// Each backend specifies an explicit conversion path.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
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
    let source_pin = identity::parse_source_pin(&args.source)?;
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
        worker::write_export_file(&file_path, adoc_text.as_bytes())?;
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
        worker::write_export_file(&file_path, &epub_bytes)?;
        Some(file_path)
    } else {
        None
    };

    let should_retain = context.retain_epub || context.out.is_none();
    let retained_pin = if should_retain {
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
    debug_assert_eq!(retained_pin.is_some(), should_retain);
    Ok(serde_json::json!({
        "bytes": epub_bytes.len(),
        "sha256": epub_sha256,
        "out-path": out_path,
        "source": retained_pin,
    }))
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
    let record_id = identity::derived_record_id(&seed);
    let revision_id = identity::derived_revision_id(&seed);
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
    let arxiv_id = source_url.and_then(html::extract_arxiv_id).ok_or_else(|| {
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
        && let Some(arxiv_id) = source_url.and_then(html::extract_arxiv_id)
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
    let tools = worker::ToolSearch::capture(std::env::var_os);
    let materials = worker::pdftotext_materials(pdf_bytes, &tools)?;
    let raw_text = pdf::decode_text(&materials.raw_bytes)?;
    let ir = pdf::parse_text_to_ir(
        &raw_text,
        title_override,
        materials.meta_title.as_deref(),
        materials.authors,
        source_url,
    );
    Ok(Extracted {
        ir,
        backend: "pdftotext".to_owned(),
        backend_version: materials.version,
    })
}

fn extract_via_arxiv_html(
    arxiv_id: &str,
    title_override: Option<&str>,
) -> Result<Extracted, crate::CliError> {
    let url = format!("https://arxiv.org/html/{arxiv_id}");
    let tools = worker::ToolSearch::capture(std::env::var_os);
    let html_bytes = worker::fetch_arxiv_html(&url, &tools)?;
    let html = String::from_utf8_lossy(&html_bytes);
    let source = identity::ArxivSource {
        id: arxiv_id,
        url: &url,
    };
    let mut ir = html::parse_arxiv_to_ir(&html, source);
    if let Some(title) = title_override {
        ir.title = title.trim().to_owned();
    }
    Ok(Extracted {
        ir,
        backend: "arxiv-html".to_owned(),
        backend_version: "arxiv-html5-v1".to_owned(),
    })
}

/// Determine the positive page count of a PDF payload via `pdfinfo`, falling
/// back to lightweight PDF structure inspection when `pdfinfo` is unavailable
/// or the payload is a minimal synthetic `%PDF-` fixture.
pub(crate) fn pdf_page_count(pdf_bytes: &[u8]) -> Result<u32, String> {
    if !pdf_bytes.starts_with(b"%PDF-") {
        return Err("input is not a valid PDF (missing %PDF- header)".to_owned());
    }
    let tools = worker::ToolSearch::capture(std::env::var_os);
    if let Some(pages) = worker::probe_page_count(pdf_bytes, &tools)? {
        return Ok(pages);
    }
    Ok(pdf::estimate_page_count(pdf_bytes))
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
    #[test]
    fn arxiv_html_parser_preserves_math_alttext_and_annotations() -> Result<(), &'static str> {
        let html = r#"
        <html><head><title>ScholarCatalyst</title></head>
        <body>
          <h1 class="ltx_title">Scholar<math alttext="\mathcal{C}"><mi>C</mi></math>atalyst</h1>
          <div class="ltx_abstract"><p>We prove <math><semantics><mi>x</mi><annotation encoding="application/x-tex">x^2 + y^2 = z^2</annotation></semantics></math>.</p></div>
          <h2>1 Introduction</h2>
          <p>Inline math <math alttext="\alpha + \beta"><mi>a</mi></math> is kept.</p>
        </body></html>"#;
        let source = super::identity::ArxivSource {
            id: "2610.02202",
            url: "https://arxiv.org/html/2610.02202",
        };
        let ir = super::html::parse_arxiv_to_ir(html, source);
        assert!(
            ir.title.contains(r"stem:[\mathcal{C}]"),
            "title: {}",
            ir.title
        );
        let abs = ir.abstract_text.as_deref().ok_or("missing abstract")?;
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
        Ok(())
    }

    #[test]
    fn pdftotext_ir_prefers_pdfinfo_title_over_first_line() {
        let raw = "TECHNICAL REPORT\n\n1. Introduction\nThis is a hyphen-\nated word.\n";
        let ir = super::pdf::parse_text_to_ir(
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

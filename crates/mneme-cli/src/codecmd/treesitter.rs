//! Pure Tree-sitter symbol/relation extraction for Rust, TypeScript/JavaScript,
//! Python, and Nix, plus optional SCIP JSON import.

type Grammar = fn() -> tree_sitter::Language;

type Extractor = fn(&mut ExtractCtx<'_>, tree_sitter::Node<'_>);

type ImportResolver = fn(
    &ParsedFile,
    &str,
    &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> Option<String>;

/// Metadata and behavior owned by one supported source language.
///
/// `define_languages!` lists each variant once and derives both the enum and
/// this table from that list, so a new language cannot be classified without
/// also supplying its labels, extensions, grammar, extractor, and import
/// resolver.
struct LanguageSpec {
    tag: &'static str,
    media_type: &'static str,
    extensions: &'static [&'static str],
    doc_extension: Option<&'static str>,
    grammar: Option<Grammar>,
    extractor: Option<Extractor>,
    resolver: Option<ImportResolver>,
}

fn rust_grammar() -> tree_sitter::Language {
    tree_sitter_rust::LANGUAGE.into()
}

fn typescript_grammar() -> tree_sitter::Language {
    tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
}

fn tsx_grammar() -> tree_sitter::Language {
    tree_sitter_typescript::LANGUAGE_TSX.into()
}

fn javascript_grammar() -> tree_sitter::Language {
    tree_sitter_javascript::LANGUAGE.into()
}

fn python_grammar() -> tree_sitter::Language {
    tree_sitter_python::LANGUAGE.into()
}

fn nix_grammar() -> tree_sitter::Language {
    tree_sitter_nix::LANGUAGE.into()
}

fn extract_ts_js_root(ctx: &mut ExtractCtx<'_>, root: tree_sitter::Node<'_>) {
    extract_ts_js(ctx, root, &[], None, Visibility::Private);
}

fn extract_python_root(ctx: &mut ExtractCtx<'_>, root: tree_sitter::Node<'_>) {
    extract_python(ctx, root, &[], None);
}

fn extract_nix_root(ctx: &mut ExtractCtx<'_>, root: tree_sitter::Node<'_>) {
    extract_nix(ctx, root, &[]);
}

macro_rules! define_languages {
    (
        $(
            $variant:ident {
                tag: $tag:literal,
                media_type: $media_type:literal,
                extensions: [$($extension:literal),* $(,)?],
                doc_extension: $doc_extension:expr,
                grammar: $grammar:expr,
                extractor: $extractor:expr,
                resolver: $resolver:expr,
            }
        ),+ $(,)?
    ) => {
        /// Source language supported by the Tree-sitter indexer.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        pub(crate) enum LanguageKind {
            $($variant),+
        }

        const LANGUAGE_SPECS: &[LanguageSpec] = &[
            $(
                LanguageSpec {
                    tag: $tag,
                    media_type: $media_type,
                    extensions: &[$($extension),*],
                    doc_extension: $doc_extension,
                    grammar: $grammar,
                    extractor: $extractor,
                    resolver: $resolver,
                }
            ),+
        ];

        const LANGUAGE_KIND_COUNT: usize = [$(stringify!($variant)),+].len();

        impl LanguageKind {
            const ALL: [Self; LANGUAGE_KIND_COUNT] = [$(Self::$variant),+];

            /// Classify a repository-relative path by extension.
            pub(crate) fn from_path(path: &str) -> Self {
                path.rsplit_once('.')
                    .and_then(|(_, suffix)| Self::from_extension(suffix))
                    .unwrap_or(Self::Other)
            }

            fn from_extension(extension: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|language| {
                    language
                        .spec()
                        .extensions
                        .iter()
                        .any(|candidate| extension.eq_ignore_ascii_case(candidate))
                })
            }

            /// Whether `token` ends in a language extension admitted from
            /// inline documentation.
            pub(crate) fn is_doc_symbol_token(token: &str) -> bool {
                let Some((_, extension)) = token.rsplit_once('.') else {
                    return false;
                };
                Self::ALL
                    .iter()
                    .any(|language| language.spec().doc_extension == Some(extension))
            }

            /// Stable lowercase language tag.
            pub(crate) const fn as_str(self) -> &'static str {
                self.spec().tag
            }

            /// Canonical media type for the retained source blob.
            pub(crate) const fn media_type(self) -> &'static str {
                self.spec().media_type
            }

            const fn spec(self) -> &'static LanguageSpec {
                &LANGUAGE_SPECS[self as usize]
            }
        }
    };
}

define_languages! {
    Rust {
        tag: "rust",
        media_type: "text/rust",
        extensions: ["rs"],
        doc_extension: Some("rs"),
        grammar: Some(rust_grammar),
        extractor: Some(extract_rust_root),
        resolver: Some(resolve_rust_import),
    },
    TypeScript {
        tag: "typescript",
        media_type: "text/typescript",
        extensions: ["ts", "mts", "cts"],
        doc_extension: Some("ts"),
        grammar: Some(typescript_grammar),
        extractor: Some(extract_ts_js_root),
        resolver: Some(resolve_relative_js_import),
    },
    Tsx {
        tag: "tsx",
        media_type: "text/typescript",
        extensions: ["tsx"],
        doc_extension: Some("tsx"),
        grammar: Some(tsx_grammar),
        extractor: Some(extract_ts_js_root),
        resolver: Some(resolve_relative_js_import),
    },
    JavaScript {
        tag: "javascript",
        media_type: "text/javascript",
        extensions: ["js", "mjs", "cjs", "jsx"],
        doc_extension: Some("js"),
        grammar: Some(javascript_grammar),
        extractor: Some(extract_ts_js_root),
        resolver: Some(resolve_relative_js_import),
    },
    Python {
        tag: "python",
        media_type: "text/x-python",
        extensions: ["py"],
        doc_extension: Some("py"),
        grammar: Some(python_grammar),
        extractor: Some(extract_python_root),
        resolver: Some(resolve_python_import),
    },
    Nix {
        tag: "nix",
        media_type: "text/x-nix",
        extensions: ["nix"],
        doc_extension: Some("nix"),
        grammar: Some(nix_grammar),
        extractor: Some(extract_nix_root),
        resolver: Some(resolve_nix_import),
    },
    Other {
        tag: "other",
        media_type: "text/plain",
        extensions: [],
        doc_extension: None,
        grammar: None,
        extractor: None,
        resolver: None,
    },
}

macro_rules! string_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $( $variant:ident => $text:literal ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        $vis enum $name {
            $($variant),+
        }

        impl $name {
            const TEXTS: [&'static str; [$(stringify!($variant)),+].len()] = [$($text),+];

            /// Stable lowercase text form emitted into Mneme records.
            $vis const fn as_str(self) -> &'static str {
                Self::TEXTS[self as usize]
            }
        }
    };
}

string_enum! {
    /// Extracted code symbol kind.
    pub(crate) enum SymbolKind {
        Module => "module",
        Fn => "fn",
        Struct => "struct",
        Trait => "trait",
        Enum => "enum",
        Type => "type",
        Test => "test",
    }
}

string_enum! {
    /// Extracted symbol visibility.
    pub(crate) enum Visibility {
        Public => "public",
        Private => "private",
    }
}

/// One symbol extracted from a source file with exact byte-span provenance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParsedSymbol {
    pub(crate) kind: SymbolKind,
    pub(crate) name: String,
    pub(crate) qualified_name: String,
    pub(crate) parent_qualified: Option<String>,
    pub(crate) visibility: Visibility,
    pub(crate) start_byte: u64,
    pub(crate) end_byte_inclusive: u64,
    pub(crate) start_line: u64,
    pub(crate) end_line: u64,
}

/// Kind of symbolic reference extracted prior to cross-file linking.
///
/// The extracted reference taxonomy is deliberately
/// closed; an added kind must state how it resolves to graph edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
// Every supported reference kind owns a distinct relation label.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum ReferenceKind {
    Imports,
    Calls,
    Implements,
}

/// One raw symbolic reference extracted from a source file.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ParsedReference {
    pub(crate) kind: ReferenceKind,
    pub(crate) source_symbol: Option<String>,
    pub(crate) source_override: Option<String>,
    pub(crate) target: String,
}

/// Deterministic Tree-sitter parse output for one source file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParsedFile {
    pub(crate) path: String,
    pub(crate) language: LanguageKind,
    pub(crate) symbols: Vec<ParsedSymbol>,
    pub(crate) references: Vec<ParsedReference>,
}

impl ParsedFile {
    fn empty(path: &str, language: LanguageKind) -> Self {
        Self {
            path: path.to_owned(),
            language,
            symbols: Vec::new(),
            references: Vec::new(),
        }
    }
}

/// Parse `bytes` for `path` using the appropriate Tree-sitter grammar.
pub(crate) fn parse_file(path: &str, bytes: &[u8]) -> Result<ParsedFile, String> {
    let language = LanguageKind::from_path(path);
    if language.spec().extractor.is_none() {
        return Ok(ParsedFile::empty(path, language));
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Ok(ParsedFile::empty(path, LanguageKind::Other));
    };
    let tree = parse_tree(path, bytes, language)?;
    let mut ctx = ExtractCtx::new(text);
    extract_tree(&mut ctx, language, tree.root_node());
    Ok(ctx.finish(path, language))
}

fn parse_tree(
    path: &str,
    bytes: &[u8],
    language: LanguageKind,
) -> Result<tree_sitter::Tree, String> {
    let grammar = language
        .spec()
        .grammar
        .ok_or_else(|| format!("no tree-sitter grammar for {path}"))?;
    let ts_lang = grammar();
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&ts_lang)
        .map_err(|error| format!("tree-sitter language init failed for {path}: {error}"))?;
    parser
        .parse(bytes, None)
        .ok_or_else(|| format!("tree-sitter failed to parse {path}"))
}

fn extract_tree(ctx: &mut ExtractCtx<'_>, language: LanguageKind, root: tree_sitter::Node<'_>) {
    if let Some(extractor) = language.spec().extractor {
        extractor(ctx, root);
    }
}

fn extract_rust_root(ctx: &mut ExtractCtx<'_>, root: tree_sitter::Node<'_>) {
    extract_rust(
        ctx,
        root,
        RustExtract {
            prefix: &[],
            parent_qualified: None,
            scope: TestScope::Normal,
            is_test_attr: false,
            is_cfg_test: false,
        },
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TestScope {
    Normal,
    CfgTest,
}

struct ExtractCtx<'a> {
    source: &'a str,
    symbols: Vec<ParsedSymbol>,
    references: Vec<ParsedReference>,
    seen_symbols: std::collections::BTreeSet<(String, String)>,
}

impl<'a> ExtractCtx<'a> {
    const fn new(source: &'a str) -> Self {
        Self {
            source,
            symbols: Vec::new(),
            references: Vec::new(),
            seen_symbols: std::collections::BTreeSet::new(),
        }
    }

    fn finish(self, path: &str, language: LanguageKind) -> ParsedFile {
        ParsedFile {
            path: path.to_owned(),
            language,
            symbols: self.symbols,
            references: dedup_refs(self.references),
        }
    }
}

/// One symbol to record, grouped so call sites stay readable and the
/// position fields cannot be transposed by mistake.
struct SymbolSpec<'a> {
    kind: SymbolKind,
    name: String,
    prefix: &'a [String],
    parent_qualified: Option<String>,
    visibility: Visibility,
    node: tree_sitter::Node<'a>,
}

/// Checked source range for one extracted symbol.
struct SymbolSpan {
    start_byte: u64,
    end_byte_inclusive: u64,
    start_line: u64,
    end_line: u64,
}

impl SymbolSpan {
    fn from_node(node: tree_sitter::Node<'_>) -> Option<Self> {
        let start_byte = u64::try_from(node.start_byte()).ok()?;
        let end_exclusive = u64::try_from(node.end_byte()).ok()?;
        if end_exclusive <= start_byte {
            return None;
        }
        Some(Self {
            start_byte,
            end_byte_inclusive: end_exclusive.checked_sub(1)?,
            start_line: u64::try_from(node.start_position().row)
                .ok()?
                .checked_add(1)?,
            end_line: u64::try_from(node.end_position().row)
                .ok()?
                .checked_add(1)?,
        })
    }
}

impl ParsedSymbol {
    fn new(spec: SymbolSpec<'_>, span: SymbolSpan, qualified_name: String) -> Self {
        Self {
            kind: spec.kind,
            name: spec.name,
            qualified_name,
            parent_qualified: spec.parent_qualified,
            visibility: spec.visibility,
            start_byte: span.start_byte,
            end_byte_inclusive: span.end_byte_inclusive,
            start_line: span.start_line,
            end_line: span.end_line,
        }
    }
}

impl<'a> ExtractCtx<'a> {
    fn slice(&self, node: tree_sitter::Node<'_>) -> &'a str {
        let start = node.start_byte();
        let end = node.end_byte();
        if start <= end && end <= self.source.len() {
            &self.source[start..end]
        } else {
            ""
        }
    }

    fn push_symbol(&mut self, spec: SymbolSpec<'_>) -> Option<String> {
        if spec.name.trim().is_empty() {
            return None;
        }
        let span = SymbolSpan::from_node(spec.node)?;
        let qualified_name = qualified_name(spec.prefix, &spec.name);
        let key = (spec.kind.as_str().to_owned(), qualified_name.clone());
        if !self.seen_symbols.insert(key) {
            return Some(qualified_name);
        }
        self.symbols
            .push(ParsedSymbol::new(spec, span, qualified_name.clone()));
        Some(qualified_name)
    }
}

fn qualified_name(prefix: &[String], name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{}::{name}", prefix.join("::"))
    }
}

fn dedup_refs(mut refs: Vec<ParsedReference>) -> Vec<ParsedReference> {
    refs.sort();
    refs.dedup();
    refs
}

fn qualified_push(prefix: &[String], name: &str) -> Vec<String> {
    let mut next = Vec::with_capacity(prefix.len().saturating_add(1));
    next.extend(prefix.iter().cloned());
    next.push(name.to_owned());
    next
}

// ---------------------------------------------------------------------------
// Rust extraction
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct RustExtract<'a> {
    prefix: &'a [String],
    parent_qualified: Option<&'a str>,
    scope: TestScope,
    is_test_attr: bool,
    is_cfg_test: bool,
}

impl<'a> RustExtract<'a> {
    fn with_attrs(self, attrs: &[&str]) -> Self {
        Self {
            is_test_attr: attrs.iter().any(|attr| rust_attr_is_test(attr)),
            is_cfg_test: attrs.iter().any(|attr| rust_attr_is_cfg_test(attr)),
            ..self
        }
    }

    fn push_named_symbol(
        &self,
        ctx: &mut ExtractCtx<'_>,
        node: tree_sitter::Node<'_>,
        kind: SymbolKind,
        visibility: Visibility,
        name: &str,
    ) -> Option<String> {
        ctx.push_symbol(SymbolSpec {
            kind,
            name: name.to_owned(),
            prefix: self.prefix,
            parent_qualified: self.parent_qualified.map(str::to_owned),
            visibility,
            node,
        })
    }

    fn push_named(
        &self,
        ctx: &mut ExtractCtx<'_>,
        node: tree_sitter::Node<'_>,
        kind: SymbolKind,
        visibility: Visibility,
    ) -> Option<String> {
        let name = rust_node_name(ctx, node)?;
        self.push_named_symbol(ctx, node, kind, visibility, name)
    }
}

fn rust_node_name<'a>(ctx: &ExtractCtx<'a>, node: tree_sitter::Node<'_>) -> Option<&'a str> {
    let name_node = node.child_by_field_name("name")?;
    Some(ctx.slice(name_node).trim())
}

fn extract_rust(ctx: &mut ExtractCtx<'_>, container: tree_sitter::Node<'_>, env: RustExtract<'_>) {
    let mut cursor = container.walk();
    let children: Vec<tree_sitter::Node<'_>> = container.children(&mut cursor).collect();
    let mut pending_attrs: Vec<&str> = Vec::with_capacity(children.len());

    for node in children {
        if node.kind() == "attribute_item" {
            pending_attrs.push(ctx.slice(node));
            continue;
        }
        let node_env = env.with_attrs(&std::mem::take(&mut pending_attrs));
        extract_rust_node(ctx, node, node_env);
    }
}

fn extract_rust_node(ctx: &mut ExtractCtx<'_>, node: tree_sitter::Node<'_>, env: RustExtract<'_>) {
    match node.kind() {
        "mod_item" => extract_rust_mod(ctx, node, env),
        "function_item" | "function_signature_item" => {
            extract_rust_function(ctx, node, env);
        }
        "struct_item" => extract_rust_struct(ctx, node, env),
        "trait_item" => extract_rust_trait(ctx, node, env),
        "enum_item" => extract_rust_enum(ctx, node, env),
        "type_item" => extract_rust_type(ctx, node, env),
        "impl_item" => extract_rust_impl(ctx, node, env),
        "use_declaration" => extract_rust_use(ctx, node, env),
        _ => {}
    }
}

fn extract_rust_mod(ctx: &mut ExtractCtx<'_>, node: tree_sitter::Node<'_>, env: RustExtract<'_>) {
    let vis = rust_visibility(ctx, node);
    let Some(name) = rust_node_name(ctx, node) else {
        return;
    };
    if let Some(body) = node.child_by_field_name("body") {
        let qname = env.push_named_symbol(ctx, node, SymbolKind::Module, vis, name);
        push_rust_module_body(ctx, body, env, name, qname.as_deref());
    } else {
        env.push_named_symbol(ctx, node, SymbolKind::Module, vis, name);
        push_rust_module_import(ctx, env, name);
    }
}

fn push_rust_module_body(
    ctx: &mut ExtractCtx<'_>,
    body: tree_sitter::Node<'_>,
    env: RustExtract<'_>,
    name: &str,
    parent_qualified: Option<&str>,
) {
    let next_prefix = qualified_push(env.prefix, name);
    let next_scope = if env.is_cfg_test {
        TestScope::CfgTest
    } else {
        env.scope
    };
    extract_rust(
        ctx,
        body,
        RustExtract {
            prefix: next_prefix.as_slice(),
            parent_qualified,
            scope: next_scope,
            is_test_attr: false,
            is_cfg_test: false,
        },
    );
}

fn push_rust_module_import(ctx: &mut ExtractCtx<'_>, env: RustExtract<'_>, name: &str) {
    ctx.references.push(ParsedReference {
        kind: ReferenceKind::Imports,
        source_symbol: env.parent_qualified.map(str::to_owned),
        source_override: None,
        target: format!("mod::{name}"),
    });
}

fn extract_rust_function(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    env: RustExtract<'_>,
) {
    let vis = rust_visibility(ctx, node);
    let kind = if env.is_test_attr {
        SymbolKind::Test
    } else {
        SymbolKind::Fn
    };
    let qname = env.push_named(ctx, node, kind, vis);
    if let Some(body) = node.child_by_field_name("body") {
        collect_rust_calls(ctx, body, qname.as_deref());
    }
}

fn extract_rust_struct(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    env: RustExtract<'_>,
) {
    let vis = rust_visibility(ctx, node);
    env.push_named(ctx, node, SymbolKind::Struct, vis);
}

fn extract_rust_trait(ctx: &mut ExtractCtx<'_>, node: tree_sitter::Node<'_>, env: RustExtract<'_>) {
    let vis = rust_visibility(ctx, node);
    let Some(name) = rust_node_name(ctx, node) else {
        return;
    };
    let qname = env.push_named_symbol(ctx, node, SymbolKind::Trait, vis, name);
    if let Some(body) = node.child_by_field_name("body") {
        push_rust_trait_body(ctx, body, env, name, qname.as_deref());
    }
}

fn push_rust_trait_body(
    ctx: &mut ExtractCtx<'_>,
    body: tree_sitter::Node<'_>,
    env: RustExtract<'_>,
    name: &str,
    parent_qualified: Option<&str>,
) {
    let next_prefix = qualified_push(env.prefix, name);
    extract_rust(
        ctx,
        body,
        RustExtract {
            prefix: next_prefix.as_slice(),
            parent_qualified,
            scope: env.scope,
            is_test_attr: false,
            is_cfg_test: false,
        },
    );
}

fn extract_rust_enum(ctx: &mut ExtractCtx<'_>, node: tree_sitter::Node<'_>, env: RustExtract<'_>) {
    let vis = rust_visibility(ctx, node);
    env.push_named(ctx, node, SymbolKind::Enum, vis);
}

fn extract_rust_type(ctx: &mut ExtractCtx<'_>, node: tree_sitter::Node<'_>, env: RustExtract<'_>) {
    let vis = rust_visibility(ctx, node);
    env.push_named(ctx, node, SymbolKind::Type, vis);
}

fn extract_rust_impl(ctx: &mut ExtractCtx<'_>, node: tree_sitter::Node<'_>, env: RustExtract<'_>) {
    let type_name = node
        .child_by_field_name("type")
        .map(|n| rust_type_head(ctx.slice(n)))
        .unwrap_or_default();
    push_rust_impl_reference(ctx, node, &type_name);
    if let Some(body) = node.child_by_field_name("body")
        && !type_name.is_empty()
    {
        push_rust_impl_body(ctx, body, env, &type_name);
    }
}

fn push_rust_impl_body(
    ctx: &mut ExtractCtx<'_>,
    body: tree_sitter::Node<'_>,
    env: RustExtract<'_>,
    type_name: &str,
) {
    let next_prefix = qualified_push(env.prefix, type_name);
    extract_rust(
        ctx,
        body,
        RustExtract {
            prefix: next_prefix.as_slice(),
            parent_qualified: Some(type_name),
            scope: env.scope,
            is_test_attr: false,
            is_cfg_test: false,
        },
    );
}

fn push_rust_impl_reference(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    type_name: &str,
) {
    let Some(trait_node) = node.child_by_field_name("trait") else {
        return;
    };
    let trait_name = rust_type_head(ctx.slice(trait_node));
    if type_name.is_empty() || trait_name.is_empty() {
        return;
    }
    ctx.references.push(ParsedReference {
        kind: ReferenceKind::Implements,
        source_symbol: None,
        source_override: Some(type_name.to_owned()),
        target: trait_name,
    });
}

fn extract_rust_use(ctx: &mut ExtractCtx<'_>, node: tree_sitter::Node<'_>, env: RustExtract<'_>) {
    if let Some(arg) = node.child_by_field_name("argument") {
        let mut paths = Vec::new();
        collect_rust_use_paths(ctx, arg, "", &mut paths);
        for path in paths {
            ctx.references.push(ParsedReference {
                kind: ReferenceKind::Imports,
                source_symbol: env.parent_qualified.map(str::to_owned),
                source_override: None,
                target: path,
            });
        }
    }
}

fn rust_attr_is_test(attr: &str) -> bool {
    let compact: String = attr.chars().filter(|ch| !ch.is_whitespace()).collect();
    compact == "#[test]"
        || compact.ends_with("::test]")
        || compact.starts_with("#[rstest")
        || compact.contains("::test(")
}

fn rust_attr_is_cfg_test(attr: &str) -> bool {
    let compact: String = attr.chars().filter(|ch| !ch.is_whitespace()).collect();
    compact == "#[cfg(test)]"
}

fn rust_visibility(ctx: &ExtractCtx<'_>, node: tree_sitter::Node<'_>) -> Visibility {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "visibility_modifier" {
            let text = ctx.slice(child).trim();
            if text == "pub" {
                return Visibility::Public;
            }
            return Visibility::Private;
        }
    }
    Visibility::Private
}

fn rust_type_head(raw: &str) -> String {
    let no_generics = raw.split('<').next().unwrap_or(raw).trim();
    no_generics
        .rsplit("::")
        .next()
        .unwrap_or(no_generics)
        .trim()
        .to_owned()
}

fn collect_rust_use_paths(
    ctx: &ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    prefix: &str,
    out: &mut Vec<String>,
) {
    let mut prefix = prefix.to_owned();
    let mut stack = vec![RustUseFrame::Visit(node)];
    while let Some(frame) = stack.pop() {
        match frame {
            RustUseFrame::PopPrefix(len) => prefix.truncate(len),
            RustUseFrame::Visit(current) => {
                visit_rust_use_node(ctx, current, &mut prefix, out, &mut stack);
            }
        }
    }
}

/// Work item for the explicit-stack Rust `use` tree walk.
///
/// Traversal frames are either a node visit or a prefix
/// pop; the same walk loop must handle any added frame kind.
// Every traversal frame specifies its next scanner step.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum RustUseFrame<'a> {
    Visit(tree_sitter::Node<'a>),
    PopPrefix(usize),
}

fn visit_rust_use_node<'a>(
    ctx: &ExtractCtx<'_>,
    node: tree_sitter::Node<'a>,
    prefix: &mut String,
    out: &mut Vec<String>,
    stack: &mut Vec<RustUseFrame<'a>>,
) {
    match node.kind() {
        "identifier" | "crate" | "super" | "self" | "metavariable" | "scoped_identifier" => {
            push_rust_use_segment((prefix.as_str(), ctx.slice(node).trim()), out);
        }
        "use_as_clause" => {
            if let Some(path) = node.child_by_field_name("path") {
                stack.push(RustUseFrame::Visit(path));
            }
        }
        "scoped_use_list" => visit_rust_use_list(ctx, node, prefix, stack),
        "use_wildcard" => {
            if !prefix.is_empty() {
                out.push(prefix.clone());
            }
        }
        _ => push_rust_use_children(node, stack),
    }
}

fn visit_rust_use_list<'a>(
    ctx: &ExtractCtx<'_>,
    node: tree_sitter::Node<'a>,
    prefix: &mut String,
    stack: &mut Vec<RustUseFrame<'a>>,
) {
    let saved_len = prefix.len();
    if let Some(path) = node.child_by_field_name("path") {
        append_rust_use_prefix(prefix, ctx.slice(path).trim());
    }
    stack.push(RustUseFrame::PopPrefix(saved_len));
    if let Some(list) = node.child_by_field_name("list") {
        stack.push(RustUseFrame::Visit(list));
    }
}

fn append_rust_use_prefix(prefix: &mut String, path: &str) {
    if path.is_empty() {
        return;
    }
    if !prefix.is_empty() {
        prefix.push_str("::");
    }
    prefix.push_str(path);
}

fn push_rust_use_segment(field: (&str, &str), out: &mut Vec<String>) {
    let (prefix, segment) = field;
    if segment.is_empty() {
        return;
    }
    if prefix.is_empty() {
        out.push(segment.to_owned());
    } else {
        out.push(format!("{prefix}::{segment}"));
    }
}

fn push_rust_use_children<'a>(node: tree_sitter::Node<'a>, stack: &mut Vec<RustUseFrame<'a>>) {
    for index in (0..node.child_count()).rev() {
        if let Some(child) = node.child(index)
            && child.is_named()
        {
            stack.push(RustUseFrame::Visit(child));
        }
    }
}

fn collect_rust_calls(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    enclosing_fn: Option<&str>,
) {
    let mut stack = vec![node];
    while let Some(cur) = stack.pop() {
        match cur.kind() {
            "call_expression" => collect_rust_call(ctx, cur, enclosing_fn),
            "macro_invocation" => collect_rust_macro(ctx, cur, enclosing_fn),
            _ => {}
        }
        let mut cursor = cur.walk();
        for child in cur.children(&mut cursor) {
            stack.push(child);
        }
    }
}

fn collect_rust_call(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    enclosing_fn: Option<&str>,
) {
    let Some(func) = node.child_by_field_name("function") else {
        return;
    };
    let target = match func.kind() {
        "identifier" | "scoped_identifier" => ctx.slice(func).trim().to_owned(),
        "field_expression" => match func.child_by_field_name("field") {
            Some(field) => ctx.slice(field).trim().to_owned(),
            None => return,
        },
        _ => return,
    };
    push_call_reference(ctx, enclosing_fn, target);
}

fn collect_rust_macro(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    enclosing_fn: Option<&str>,
) {
    let Some(mac) = node.child_by_field_name("macro") else {
        return;
    };
    let target = ctx.slice(mac).trim().to_owned();
    push_call_reference(ctx, enclosing_fn, target);
}

fn push_call_reference(ctx: &mut ExtractCtx<'_>, enclosing_fn: Option<&str>, target: String) {
    if target.is_empty() {
        return;
    }
    ctx.references.push(ParsedReference {
        kind: ReferenceKind::Calls,
        source_symbol: enclosing_fn.map(str::to_owned),
        source_override: None,
        target,
    });
}

fn push_implements_reference(ctx: &mut ExtractCtx<'_>, node: tree_sitter::Node<'_>, owner: &str) {
    let target = ctx.slice(node).trim().to_owned();
    if target.is_empty() {
        return;
    }
    ctx.references.push(ParsedReference {
        kind: ReferenceKind::Implements,
        source_symbol: None,
        source_override: Some(owner.to_owned()),
        target,
    });
}

// ---------------------------------------------------------------------------
// TypeScript / TSX / JavaScript extraction
// ---------------------------------------------------------------------------

struct SymbolScope<'a> {
    prefix: &'a [String],
    parent_qualified: Option<&'a str>,
    visibility: Visibility,
}

impl<'a> SymbolScope<'a> {
    const fn new(
        prefix: &'a [String],
        parent_qualified: Option<&'a str>,
        visibility: Visibility,
    ) -> Self {
        Self {
            prefix,
            parent_qualified,
            visibility,
        }
    }

    fn push_named(
        &self,
        ctx: &mut ExtractCtx<'_>,
        node: tree_sitter::Node<'_>,
        kind: SymbolKind,
        name: &str,
    ) -> Option<String> {
        ctx.push_symbol(SymbolSpec {
            kind,
            name: name.to_owned(),
            prefix: self.prefix,
            parent_qualified: self.parent_qualified.map(str::to_owned),
            visibility: self.visibility,
            node,
        })
    }

    fn push_function(
        &self,
        ctx: &mut ExtractCtx<'_>,
        node: tree_sitter::Node<'_>,
        name_node: tree_sitter::Node<'_>,
    ) -> Option<String> {
        let name = ctx.slice(name_node).trim();
        self.push_named(ctx, node, ts_symbol_kind(name), name)
    }
}

fn ts_symbol_kind(name: &str) -> SymbolKind {
    if name.starts_with("test_") {
        SymbolKind::Test
    } else {
        SymbolKind::Fn
    }
}

fn extract_ts_js(
    ctx: &mut ExtractCtx<'_>,
    container: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
    inherited_vis: Visibility,
) {
    let mut cursor = container.walk();
    if !cursor.goto_first_child() {
        return;
    }
    debug_assert!(
        cursor.depth() >= 1,
        "the walk started at a descendant of the container"
    );
    loop {
        let node = cursor.node();
        debug_assert!(
            node.start_byte() <= node.end_byte(),
            "tree-sitter nodes carry ordered byte spans"
        );
        if node.kind() == "export_statement" {
            if let Some(decl) = node.child_by_field_name("declaration") {
                extract_ts_js_node(ctx, decl, prefix, parent_qualified, Visibility::Public);
            } else if cursor.goto_first_child() {
                continue;
            }
        } else {
            let vis = if cursor.depth() == 1 {
                inherited_vis
            } else {
                Visibility::Public
            };
            extract_ts_js_node(ctx, node, prefix, parent_qualified, vis);
        }
        if !next_ts_sibling(&mut cursor) {
            return;
        }
    }
}

// Only declaration-less export wrappers are descended into. Resume at the
// nearest unvisited sibling without crossing the original container boundary.
fn next_ts_sibling(cursor: &mut tree_sitter::TreeCursor<'_>) -> bool {
    while cursor.depth() != 0 {
        if cursor.goto_next_sibling() {
            return true;
        }
        if !cursor.goto_parent() {
            return false;
        }
    }
    false
}

fn extract_ts_js_node(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
    vis: Visibility,
) {
    match node.kind() {
        "function_declaration" | "generator_function_declaration" => {
            extract_ts_function_decl(ctx, node, prefix, parent_qualified, vis);
        }
        "lexical_declaration" | "variable_declaration" => {
            extract_ts_variable_decl(ctx, node, prefix, parent_qualified, vis);
        }
        "class_declaration" => extract_ts_class(ctx, node, prefix, parent_qualified, vis),
        "interface_declaration" | "enum_declaration" | "type_alias_declaration" => {
            extract_ts_named(ctx, node, prefix, parent_qualified, vis);
        }
        "internal_module" | "module" => extract_ts_module(ctx, node, prefix, parent_qualified, vis),
        "import_statement" => extract_ts_import(ctx, node, parent_qualified),
        "expression_statement" => {
            extract_ts_expression_statement(ctx, node, prefix, parent_qualified);
        }
        _ => {}
    }
}

fn extract_ts_function_decl(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
    vis: Visibility,
) {
    let scope = SymbolScope::new(prefix, parent_qualified, vis);
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let qname = scope.push_function(ctx, node, name_node);
    if let Some(body) = node.child_by_field_name("body") {
        collect_ts_js_calls(ctx, body, qname.as_deref());
    }
}

fn extract_ts_variable_decl(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
    vis: Visibility,
) {
    let scope = SymbolScope::new(prefix, parent_qualified, vis);
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "variable_declarator" {
            extract_ts_variable(ctx, child, &scope);
        }
    }
}

fn extract_ts_variable(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    scope: &SymbolScope<'_>,
) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let Some(value_node) = node.child_by_field_name("value") else {
        return;
    };
    if !matches!(
        value_node.kind(),
        "arrow_function" | "function_expression" | "function"
    ) {
        return;
    }
    let qname = scope.push_function(ctx, node, name_node);
    if let Some(body) = value_node.child_by_field_name("body") {
        collect_ts_js_calls(ctx, body, qname.as_deref());
    }
}

fn extract_ts_class(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
    vis: Visibility,
) {
    let scope = SymbolScope::new(prefix, parent_qualified, vis);
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = ctx.slice(name_node).trim();
    let qname = scope.push_named(ctx, node, SymbolKind::Struct, name);
    extract_ts_heritage(ctx, node, qname.as_deref().unwrap_or(name));
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    let next_prefix = qualified_push(prefix, name);
    let member_scope = SymbolScope::new(&next_prefix, qname.as_deref(), vis);
    extract_ts_methods(ctx, body, &member_scope);
}

fn extract_ts_methods(
    ctx: &mut ExtractCtx<'_>,
    body: tree_sitter::Node<'_>,
    scope: &SymbolScope<'_>,
) {
    let mut cursor = body.walk();
    for member in body.children(&mut cursor) {
        if member.kind() != "method_definition" {
            continue;
        }
        let Some(mname) = member.child_by_field_name("name") else {
            continue;
        };
        let mqname = scope.push_function(ctx, member, mname);
        if let Some(mbody) = member.child_by_field_name("body") {
            collect_ts_js_calls(ctx, mbody, mqname.as_deref());
        }
    }
}

fn extract_ts_named(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
    vis: Visibility,
) {
    let kind = match node.kind() {
        "interface_declaration" => SymbolKind::Trait,
        "enum_declaration" => SymbolKind::Enum,
        _ => SymbolKind::Type,
    };
    if let Some(name_node) = node.child_by_field_name("name") {
        let scope = SymbolScope::new(prefix, parent_qualified, vis);
        let name = ctx.slice(name_node).trim();
        scope.push_named(ctx, node, kind, name);
    }
}

fn extract_ts_module(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
    vis: Visibility,
) {
    let scope = SymbolScope::new(prefix, parent_qualified, vis);
    if let Some(name_node) = node.child_by_field_name("name") {
        let name = unquote(ctx.slice(name_node));
        let qname = scope.push_named(ctx, node, SymbolKind::Module, &name);
        if let Some(body) = node.child_by_field_name("body") {
            let next_prefix = qualified_push(prefix, &name);
            extract_ts_js(ctx, body, &next_prefix, qname.as_deref(), vis);
        }
    }
}

fn extract_ts_import(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    parent_qualified: Option<&str>,
) {
    if let Some(src) = node.child_by_field_name("source") {
        let spec = unquote(ctx.slice(src));
        if !spec.is_empty() {
            ctx.references.push(ParsedReference {
                kind: ReferenceKind::Imports,
                source_symbol: parent_qualified.map(str::to_owned),
                source_override: None,
                target: spec,
            });
        }
    }
}

fn extract_ts_expression_statement(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "call_expression" {
            maybe_extract_ts_test_call(ctx, child, prefix, parent_qualified);
        }
    }
}

fn maybe_extract_ts_test_call(
    ctx: &mut ExtractCtx<'_>,
    call_node: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
) {
    let scope = SymbolScope::new(prefix, parent_qualified, Visibility::Private);
    let Some((test_name, callback)) = ts_test_case(ctx, call_node) else {
        return;
    };
    let qname = scope.push_named(ctx, call_node, SymbolKind::Test, &test_name);
    collect_ts_js_calls(ctx, callback, qname.as_deref());
}

fn ts_test_case<'a>(
    ctx: &ExtractCtx<'_>,
    call_node: tree_sitter::Node<'a>,
) -> Option<(String, tree_sitter::Node<'a>)> {
    let func = call_node.child_by_field_name("function")?;
    let callee = ctx.slice(func).trim();
    if callee != "test" && callee != "it" {
        return None;
    }
    let args = call_node.child_by_field_name("arguments")?;
    let name = args.named_child(0)?;
    if name.kind() != "string" {
        return None;
    }
    let callback = args.named_child(1)?;
    Some((unquote(ctx.slice(name)), callback))
}

fn extract_ts_heritage(ctx: &mut ExtractCtx<'_>, class_node: tree_sitter::Node<'_>, owner: &str) {
    let mut cursor = class_node.walk();
    for child in class_node.children(&mut cursor) {
        if child.kind() == "class_heritage" {
            let mut hcursor = child.walk();
            for clause in child.children(&mut hcursor) {
                if matches!(clause.kind(), "implements_clause" | "extends_clause") {
                    let mut ccursor = clause.walk();
                    for item in clause.children(&mut ccursor) {
                        if matches!(item.kind(), "type_identifier" | "identifier") {
                            push_implements_reference(ctx, item, owner);
                        }
                    }
                }
            }
        }
    }
}

fn collect_ts_js_calls(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    enclosing_fn: Option<&str>,
) {
    let mut stack = vec![node];
    while let Some(cur) = stack.pop() {
        if cur.kind() == "call_expression" {
            collect_ts_js_call(ctx, cur, enclosing_fn);
        }
        let mut cursor = cur.walk();
        for child in cur.children(&mut cursor) {
            stack.push(child);
        }
    }
}

fn collect_ts_js_call(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    enclosing_fn: Option<&str>,
) {
    let Some(func) = node.child_by_field_name("function") else {
        return;
    };
    let target = match func.kind() {
        "identifier" => ctx.slice(func).trim().to_owned(),
        "member_expression" => match func.child_by_field_name("property") {
            Some(property) => ctx.slice(property).trim().to_owned(),
            None => return,
        },
        _ => return,
    };
    push_call_reference(ctx, enclosing_fn, target);
}

// ---------------------------------------------------------------------------
// Python extraction
// ---------------------------------------------------------------------------

fn extract_python(
    ctx: &mut ExtractCtx<'_>,
    container: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
) {
    let mut cursor = container.walk();
    for raw_node in container.children(&mut cursor) {
        let node = if raw_node.kind() == "decorated_definition" {
            raw_node
                .child_by_field_name("definition")
                .unwrap_or(raw_node)
        } else {
            raw_node
        };
        extract_python_node(ctx, node, raw_node, prefix, parent_qualified);
    }
}

fn extract_python_node(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    raw_node: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
) {
    match node.kind() {
        "function_definition" => {
            extract_python_function(ctx, node, raw_node, prefix, parent_qualified);
        }
        "class_definition" => {
            extract_python_class(ctx, node, raw_node, prefix, parent_qualified);
        }
        "type_alias_statement" => extract_python_type_alias(ctx, node, prefix, parent_qualified),
        "import_statement" => extract_python_import(ctx, node, parent_qualified),
        "import_from_statement" => extract_python_import_from(ctx, node, parent_qualified),
        _ => {}
    }
}

fn python_visibility(name: &str) -> Visibility {
    if name.starts_with('_') {
        Visibility::Private
    } else {
        Visibility::Public
    }
}

fn extract_python_function(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    raw_node: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = ctx.slice(name_node).trim();
    let scope = SymbolScope::new(prefix, parent_qualified, python_visibility(name));
    let qname = scope.push_named(ctx, raw_node, ts_symbol_kind(name), name);
    if let Some(body) = node.child_by_field_name("body") {
        collect_python_calls(ctx, body, qname.as_deref());
    }
}

fn extract_python_class(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    raw_node: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = ctx.slice(name_node).trim();
    let scope = SymbolScope::new(prefix, parent_qualified, python_visibility(name));
    let qname = scope.push_named(ctx, raw_node, SymbolKind::Struct, name);
    if let Some(supers) = node.child_by_field_name("superclasses") {
        let owner = qname.as_deref().unwrap_or(name);
        push_python_supers(ctx, supers, owner);
    }
    if let Some(body) = node.child_by_field_name("body") {
        let next_prefix = qualified_push(prefix, name);
        extract_python(ctx, body, &next_prefix, qname.as_deref());
    }
}

fn push_python_supers(ctx: &mut ExtractCtx<'_>, supers: tree_sitter::Node<'_>, owner: &str) {
    let mut cursor = supers.walk();
    for sup in supers.children(&mut cursor) {
        if matches!(sup.kind(), "identifier" | "attribute") {
            push_implements_reference(ctx, sup, owner);
        }
    }
}

fn extract_python_type_alias(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
) {
    if let Some(left) = node.child_by_field_name("left") {
        let name = ctx.slice(left).trim().to_owned();
        ctx.push_symbol(SymbolSpec {
            kind: SymbolKind::Type,
            name: name.clone(),
            prefix,
            parent_qualified: parent_qualified.map(str::to_owned),
            visibility: python_visibility(&name),
            node,
        });
    }
}

fn push_python_import(ctx: &mut ExtractCtx<'_>, parent_qualified: Option<&str>, target: &str) {
    if target.is_empty() {
        return;
    }
    ctx.references.push(ParsedReference {
        kind: ReferenceKind::Imports,
        source_symbol: parent_qualified.map(str::to_owned),
        source_override: None,
        target: target.to_owned(),
    });
}

fn extract_python_import(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    parent_qualified: Option<&str>,
) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        let target = if child.kind() == "dotted_name" {
            Some(ctx.slice(child).trim())
        } else if child.kind() == "aliased_import" {
            child
                .child_by_field_name("name")
                .map(|name| ctx.slice(name).trim())
        } else {
            None
        };
        if let Some(target) = target {
            push_python_import(ctx, parent_qualified, target);
        }
    }
}

fn extract_python_import_from(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    parent_qualified: Option<&str>,
) {
    if let Some(module) = node.child_by_field_name("module_name") {
        let target = ctx.slice(module).trim();
        push_python_import(ctx, parent_qualified, target);
    }
}

fn collect_python_calls(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    enclosing_fn: Option<&str>,
) {
    let mut stack = vec![node];
    while let Some(cur) = stack.pop() {
        if cur.kind() == "call" {
            collect_python_call(ctx, cur, enclosing_fn);
        }
        let mut cursor = cur.walk();
        for child in cur.children(&mut cursor) {
            stack.push(child);
        }
    }
}

fn collect_python_call(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    enclosing_fn: Option<&str>,
) {
    let Some(func) = node.child_by_field_name("function") else {
        return;
    };
    let target = match func.kind() {
        "identifier" => ctx.slice(func).trim().to_owned(),
        "attribute" => match func.child_by_field_name("attribute") {
            Some(attribute) => ctx.slice(attribute).trim().to_owned(),
            None => return,
        },
        _ => return,
    };
    push_call_reference(ctx, enclosing_fn, target);
}

// ---------------------------------------------------------------------------
// Nix extraction
// ---------------------------------------------------------------------------

fn extract_nix(ctx: &mut ExtractCtx<'_>, root: tree_sitter::Node<'_>, prefix: &[String]) {
    collect_nix_node(ctx, root, prefix, None);
}

fn collect_nix_node(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
) {
    let root_parent = parent_qualified.map(std::sync::Arc::<str>::from);
    let mut walk = NixWalk {
        prefix: prefix.to_vec(),
        stack: vec![NixFrame::Visit {
            node,
            parent: root_parent,
        }],
    };
    walk.run(ctx);
}

/// Work item for the explicit-stack Nix binding walk.
///
/// Traversal frames are either a node visit or a prefix
/// pop; the same walk loop must handle any added frame kind.
// Every Nix traversal frame specifies its own binding transition.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum NixFrame<'a> {
    Visit {
        node: tree_sitter::Node<'a>,
        parent: Option<std::sync::Arc<str>>,
    },
    PopPrefix,
}

struct NixWalk<'a> {
    prefix: Vec<String>,
    stack: Vec<NixFrame<'a>>,
}

impl<'a> NixWalk<'a> {
    fn run(&mut self, ctx: &mut ExtractCtx<'_>) {
        while let Some(frame) = self.stack.pop() {
            match frame {
                NixFrame::PopPrefix => {
                    self.prefix.pop();
                }
                NixFrame::Visit { node, parent } => self.visit(ctx, node, parent),
            }
        }
    }

    fn visit(
        &mut self,
        ctx: &mut ExtractCtx<'_>,
        node: tree_sitter::Node<'a>,
        parent: Option<std::sync::Arc<str>>,
    ) {
        match node.kind() {
            "binding" => self.visit_binding(ctx, node, parent),
            "apply_expression" => {
                collect_nix_calls_and_imports(ctx, node, parent.as_deref());
            }
            _ => push_nix_children(&mut self.stack, node, parent),
        }
    }

    fn visit_binding(
        &mut self,
        ctx: &mut ExtractCtx<'_>,
        node: tree_sitter::Node<'a>,
        parent: Option<std::sync::Arc<str>>,
    ) {
        let Some(attrpath) = node.child_by_field_name("attrpath") else {
            return;
        };
        let Some(expr) = node.child_by_field_name("expression") else {
            return;
        };
        let name = ctx.slice(attrpath).trim();
        let expression = unwrap_nix_parens(expr);
        match expression.kind() {
            "function_expression" => {
                self.visit_function_binding(ctx, node, parent, name, expression);
            }
            "attrset_expression" | "rec_attrset_expression" | "let_attrset_expression" => {
                self.open_attrset(ctx, node, parent, name, expression);
            }
            _ => collect_nix_calls_and_imports(ctx, expression, parent.as_deref()),
        }
    }

    fn visit_function_binding(
        &mut self,
        ctx: &mut ExtractCtx<'_>,
        node: tree_sitter::Node<'a>,
        parent: Option<std::sync::Arc<str>>,
        name: &str,
        expression: tree_sitter::Node<'a>,
    ) {
        let scope = SymbolScope::new(&self.prefix, parent.as_deref(), nix_visibility(name));
        let qname = scope.push_named(ctx, node, SymbolKind::Fn, name);
        collect_nix_calls_and_imports(ctx, expression, qname.as_deref());
    }

    fn open_attrset(
        &mut self,
        ctx: &mut ExtractCtx<'_>,
        node: tree_sitter::Node<'a>,
        parent: Option<std::sync::Arc<str>>,
        name: &str,
        body: tree_sitter::Node<'a>,
    ) {
        let scope = SymbolScope::new(&self.prefix, parent.as_deref(), nix_visibility(name));
        let qname = scope.push_named(ctx, node, SymbolKind::Module, name);
        self.prefix.push(name.to_owned());
        self.stack.push(NixFrame::PopPrefix);
        push_nix_children(
            &mut self.stack,
            body,
            qname.map(std::sync::Arc::<str>::from),
        );
    }
}

fn nix_visibility(name: &str) -> Visibility {
    if name.starts_with('_') {
        Visibility::Private
    } else {
        Visibility::Public
    }
}

fn push_nix_children<'a>(
    stack: &mut Vec<NixFrame<'a>>,
    node: tree_sitter::Node<'a>,
    parent: Option<std::sync::Arc<str>>,
) {
    for index in (0..node.child_count()).rev() {
        if let Some(child) = node.child(index) {
            stack.push(NixFrame::Visit {
                node: child,
                parent: parent.clone(),
            });
        }
    }
}

fn unwrap_nix_parens(mut node: tree_sitter::Node<'_>) -> tree_sitter::Node<'_> {
    while node.kind() == "parenthesized_expression" {
        let mut cursor = node.walk();
        let inner = node.children(&mut cursor).find(tree_sitter::Node::is_named);
        match inner {
            Some(child) => node = child,
            None => break,
        }
    }
    node
}

fn collect_nix_calls_and_imports(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    enclosing_fn: Option<&str>,
) {
    let mut stack = vec![node];
    while let Some(cur) = stack.pop() {
        if cur.kind() == "apply_expression" {
            collect_nix_apply(ctx, cur, enclosing_fn);
        }
        let mut cursor = cur.walk();
        for child in cur.children(&mut cursor) {
            stack.push(child);
        }
    }
}

fn collect_nix_apply(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    enclosing_fn: Option<&str>,
) {
    let Some(func) = node.child_by_field_name("function") else {
        return;
    };
    let arg = node.child_by_field_name("argument");
    let ftext = ctx.slice(func).trim();
    if ftext == "import"
        && let Some(a) = arg
    {
        push_nix_import(ctx, a, enclosing_fn);
        return;
    }
    push_nix_call(ctx, func, ftext, enclosing_fn);
}

fn push_nix_import(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    enclosing_fn: Option<&str>,
) {
    let target = ctx.slice(node).trim().to_owned();
    if target.is_empty() {
        return;
    }
    ctx.references.push(ParsedReference {
        kind: ReferenceKind::Imports,
        source_symbol: enclosing_fn.map(str::to_owned),
        source_override: None,
        target,
    });
}

fn push_nix_call(
    ctx: &mut ExtractCtx<'_>,
    func: tree_sitter::Node<'_>,
    ftext: &str,
    enclosing_fn: Option<&str>,
) {
    let target = match func.kind() {
        "variable_expression" => ftext.to_owned(),
        "select_expression" => match func.child_by_field_name("attrpath") {
            Some(attrpath) => ctx.slice(attrpath).trim().to_owned(),
            None => return,
        },
        _ => return,
    };
    push_call_reference(ctx, enclosing_fn, target);
}

fn unquote(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\''))
            || (trimmed.starts_with('`') && trimmed.ends_with('`')))
    {
        let end = trimmed.len().saturating_sub(1);
        trimmed[1..end].to_owned()
    } else {
        trimmed.to_owned()
    }
}

// ---------------------------------------------------------------------------
// Cross-file symbol/module resolution & optional SCIP JSON import
// ---------------------------------------------------------------------------

/// A known symbol in the repository index used to resolve cross-file calls,
/// imports, and trait implementations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IndexedSymbolRef {
    pub(crate) record_id: mneme_core::RecordId,
    pub(crate) file_path: String,
    pub(crate) kind: SymbolKind,
    pub(crate) name: String,
    pub(crate) qualified_name: String,
}

/// Resolved graph edge between two Mneme entity IDs.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ResolvedEdge {
    pub(crate) relation_type: &'static str,
    pub(crate) from: mneme_core::RecordId,
    pub(crate) to: mneme_core::RecordId,
    pub(crate) origin_file: String,
}

/// Lookup index across all files and symbols in a repository.
pub(crate) struct RepoSymbolTable {
    pub(crate) files: std::collections::BTreeMap<String, mneme_core::RecordId>,
    pub(crate) by_file_qname:
        std::collections::BTreeMap<String, std::collections::BTreeMap<String, IndexedSymbolRef>>,
    pub(crate) by_qname: std::collections::BTreeMap<String, Vec<IndexedSymbolRef>>,
    pub(crate) by_name: std::collections::BTreeMap<String, Vec<IndexedSymbolRef>>,
}

impl RepoSymbolTable {
    pub(crate) fn build(
        files: std::collections::BTreeMap<String, mneme_core::RecordId>,
        symbols: Vec<IndexedSymbolRef>,
    ) -> Self {
        let by_file_qname = index_file_qnames(&symbols);
        let (by_qname, by_name) = index_symbol_names(symbols);
        Self {
            files,
            by_file_qname,
            by_qname,
            by_name,
        }
    }

    /// Resolve raw references from `parsed` into concrete `ResolvedEdge`s.
    pub(crate) fn resolve_file_references(&self, parsed: &ParsedFile) -> Vec<ResolvedEdge> {
        let Some(&file_id) = self.files.get(&parsed.path) else {
            return Vec::new();
        };
        let mut edges = std::collections::BTreeSet::new();
        let mut imported_files: Vec<String> = Vec::with_capacity(parsed.references.len());
        // First pass: resolve imports so calls can prefer symbols in imported files.
        self.resolve_import_edges(parsed, file_id, &mut imported_files, &mut edges);
        // Second pass: resolve calls, tests, and implements.
        self.resolve_reference_edges(parsed, &imported_files, &mut edges);
        edges.into_iter().collect()
    }

    fn resolve_import_edges(
        &self,
        parsed: &ParsedFile,
        file_id: mneme_core::RecordId,
        imported_files: &mut Vec<String>,
        edges: &mut std::collections::BTreeSet<ResolvedEdge>,
    ) {
        for r in &parsed.references {
            if r.kind == ReferenceKind::Imports {
                self.resolve_one_import(parsed, file_id, r, imported_files, edges);
            }
        }
    }

    fn resolve_one_import(
        &self,
        parsed: &ParsedFile,
        file_id: mneme_core::RecordId,
        r: &ParsedReference,
        imported_files: &mut Vec<String>,
        edges: &mut std::collections::BTreeSet<ResolvedEdge>,
    ) {
        if let Some(target_file_id) = self.resolve_import_file(parsed, file_id, r, imported_files) {
            if let Some(target_file_id) = target_file_id {
                edges.insert(ResolvedEdge {
                    relation_type: "imports",
                    from: self.reference_source(parsed, r, file_id),
                    to: target_file_id,
                    origin_file: parsed.path.clone(),
                });
            }
            return;
        }
        self.resolve_import_symbol(parsed, file_id, r, imported_files, edges);
    }

    fn resolve_import_symbol(
        &self,
        parsed: &ParsedFile,
        file_id: mneme_core::RecordId,
        r: &ParsedReference,
        imported_files: &[String],
        edges: &mut std::collections::BTreeSet<ResolvedEdge>,
    ) {
        let Some(target_sym) = self.resolve_symbol(parsed, imported_files, &r.target) else {
            return;
        };
        let from_id = self.reference_source(parsed, r, file_id);
        if from_id != target_sym.record_id {
            edges.insert(ResolvedEdge {
                relation_type: "imports",
                from: from_id,
                to: target_sym.record_id,
                origin_file: parsed.path.clone(),
            });
        }
    }

    fn resolve_import_file(
        &self,
        parsed: &ParsedFile,
        file_id: mneme_core::RecordId,
        r: &ParsedReference,
        imported_files: &mut Vec<String>,
    ) -> Option<Option<mneme_core::RecordId>> {
        let target_file = resolve_import_to_file(parsed, &r.target, &self.files)?;
        let target_file_id = self.files.get(&target_file).copied();
        if let Some(target_file_id) = target_file_id
            && target_file_id != file_id
        {
            imported_files.push(target_file);
            return Some(Some(target_file_id));
        }
        Some(None)
    }

    fn reference_source(
        &self,
        parsed: &ParsedFile,
        r: &ParsedReference,
        fallback: mneme_core::RecordId,
    ) -> mneme_core::RecordId {
        r.source_symbol
            .as_deref()
            .and_then(|q| {
                self.by_file_qname
                    .get(&parsed.path)
                    .and_then(|by_qname| by_qname.get(q))
            })
            .map_or(fallback, |s| s.record_id)
    }

    fn resolve_reference_edges(
        &self,
        parsed: &ParsedFile,
        imported_files: &[String],
        edges: &mut std::collections::BTreeSet<ResolvedEdge>,
    ) {
        for r in &parsed.references {
            match r.kind {
                ReferenceKind::Imports => {}
                ReferenceKind::Calls => {
                    self.resolve_call_edge(parsed, imported_files, r, edges);
                }
                ReferenceKind::Implements => {
                    self.resolve_implements_edge(parsed, imported_files, r, edges);
                }
            }
        }
    }

    fn resolve_call_edge(
        &self,
        parsed: &ParsedFile,
        imported_files: &[String],
        r: &ParsedReference,
        edges: &mut std::collections::BTreeSet<ResolvedEdge>,
    ) {
        let Some((src_sym, dst_sym)) = self.call_edge_symbols(parsed, imported_files, r) else {
            return;
        };
        if src_sym.record_id == dst_sym.record_id {
            return;
        }
        self.push_call_edges(parsed, src_sym, dst_sym, edges);
    }

    fn push_call_edges(
        &self,
        parsed: &ParsedFile,
        src_sym: &IndexedSymbolRef,
        dst_sym: &IndexedSymbolRef,
        edges: &mut std::collections::BTreeSet<ResolvedEdge>,
    ) {
        edges.insert(ResolvedEdge {
            relation_type: "calls",
            from: src_sym.record_id,
            to: dst_sym.record_id,
            origin_file: parsed.path.clone(),
        });
        if src_sym.kind == SymbolKind::Test {
            edges.insert(ResolvedEdge {
                relation_type: "tests",
                from: src_sym.record_id,
                to: dst_sym.record_id,
                origin_file: parsed.path.clone(),
            });
        }
    }

    fn call_edge_symbols<'a>(
        &'a self,
        parsed: &ParsedFile,
        imported_files: &[String],
        r: &ParsedReference,
    ) -> Option<(&'a IndexedSymbolRef, &'a IndexedSymbolRef)> {
        let src_qname = r.source_symbol.as_deref()?;
        let src_sym = self
            .by_file_qname
            .get(&parsed.path)
            .and_then(|by_qname| by_qname.get(src_qname))?;
        let dst_sym = self.resolve_symbol(parsed, imported_files, &r.target)?;
        Some((src_sym, dst_sym))
    }

    fn resolve_implements_edge(
        &self,
        parsed: &ParsedFile,
        imported_files: &[String],
        r: &ParsedReference,
        edges: &mut std::collections::BTreeSet<ResolvedEdge>,
    ) {
        let Some(owner_name) = r.source_override.as_deref() else {
            return;
        };
        let Some(src_sym) = self.resolve_symbol(parsed, imported_files, owner_name) else {
            return;
        };
        let Some(dst_sym) = self.resolve_symbol(parsed, imported_files, &r.target) else {
            return;
        };
        if src_sym.record_id != dst_sym.record_id {
            edges.insert(ResolvedEdge {
                relation_type: "implements",
                from: src_sym.record_id,
                to: dst_sym.record_id,
                origin_file: parsed.path.clone(),
            });
        }
    }

    fn resolve_symbol(
        &self,
        parsed: &ParsedFile,
        imported_files: &[String],
        query: &str,
    ) -> Option<&IndexedSymbolRef> {
        let current_file = parsed.path.as_str();
        let normalized = query.strip_prefix("crate::").unwrap_or(query);
        if let Some(exact) = self.local_symbol((current_file, normalized)) {
            return Some(exact);
        }
        let short = normalized.rsplit("::").next().unwrap_or(normalized);
        if let Some(local) = self.local_symbol((current_file, short)) {
            return Some(local);
        }
        self.unique_named_symbol((normalized, short), imported_files)
    }

    fn local_symbol(&self, field: (&str, &str)) -> Option<&IndexedSymbolRef> {
        let (file_path, name) = field;
        self.by_file_qname
            .get(file_path)
            .and_then(|by_qname| by_qname.get(name))
    }

    fn unique_named_symbol(
        &self,
        field: (&str, &str),
        imported_files: &[String],
    ) -> Option<&IndexedSymbolRef> {
        let (normalized, short) = field;
        if let Some(candidates) = self.by_qname.get(normalized)
            && candidates.len() == 1
        {
            return candidates.first();
        }
        self.named_symbol(short, imported_files)
    }

    fn named_symbol(&self, short: &str, imported_files: &[String]) -> Option<&IndexedSymbolRef> {
        if let Some(candidates) = self.by_name.get(short) {
            if let Some(in_imported) = candidates
                .iter()
                .find(|c| imported_files.contains(&c.file_path))
            {
                return Some(in_imported);
            }
            if candidates.len() == 1 {
                return candidates.first();
            }
        }
        None
    }
}

fn index_file_qnames(
    symbols: &[IndexedSymbolRef],
) -> std::collections::BTreeMap<String, std::collections::BTreeMap<String, IndexedSymbolRef>> {
    let mut by_file_qname: std::collections::BTreeMap<
        String,
        std::collections::BTreeMap<String, IndexedSymbolRef>,
    > = std::collections::BTreeMap::new();
    for symbol in symbols {
        by_file_qname
            .entry(symbol.file_path.clone())
            .or_default()
            .insert(symbol.qualified_name.clone(), symbol.clone());
    }
    by_file_qname
}

fn index_symbol_names(
    symbols: Vec<IndexedSymbolRef>,
) -> (
    std::collections::BTreeMap<String, Vec<IndexedSymbolRef>>,
    std::collections::BTreeMap<String, Vec<IndexedSymbolRef>>,
) {
    let mut by_qname: std::collections::BTreeMap<String, Vec<IndexedSymbolRef>> =
        std::collections::BTreeMap::new();
    let mut by_name: std::collections::BTreeMap<String, Vec<IndexedSymbolRef>> =
        std::collections::BTreeMap::new();
    for symbol in symbols {
        by_qname
            .entry(symbol.qualified_name.clone())
            .or_default()
            .push(symbol.clone());
        by_name.entry(symbol.name.clone()).or_default().push(symbol);
    }
    (by_qname, by_name)
}

fn resolve_import_to_file(
    parsed: &ParsedFile,
    target: &str,
    files: &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> Option<String> {
    let resolve = parsed.language.spec().resolver?;
    resolve(parsed, target, files)
}

fn resolve_rust_import(
    parsed: &ParsedFile,
    target: &str,
    files: &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> Option<String> {
    let importer_path = parsed.path.as_str();
    if let Some(mod_name) = target.strip_prefix("mod::") {
        return resolve_rust_mod_import((importer_path, mod_name), files);
    }
    let parts: Vec<&str> = target.split("::").collect();
    let (base_dir, rest) = rust_import_base(&parts, importer_path, files)?;
    resolve_rust_joined(&base_dir, rest, files)
}

fn resolve_rust_mod_import(
    field: (&str, &str),
    files: &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> Option<String> {
    let (importer_path, mod_name) = field;
    let mod_base = rust_module_dir(importer_path);
    let direct = join_rel(mod_base, RelPath(&format!("{mod_name}.rs")));
    if files.contains_key(&direct) {
        return Some(direct);
    }
    let nested = join_rel(mod_base, RelPath(&format!("{mod_name}/mod.rs")));
    files.contains_key(&nested).then_some(nested)
}

fn rust_module_dir(importer_path: &str) -> &str {
    let stem = importer_path
        .rsplit_once('/')
        .map_or(importer_path, |(_, file)| file);
    if matches!(stem, "lib.rs" | "main.rs" | "mod.rs") {
        parent_dir(importer_path)
    } else {
        importer_path.strip_suffix(".rs").unwrap_or(importer_path)
    }
}

fn rust_import_base<'a>(
    parts: &'a [&'a str],
    importer_path: &str,
    files: &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> Option<(String, &'a [&'a str])> {
    let first = *parts.first()?;
    if first == "crate" {
        return Some((crate_src_root(importer_path, files), &parts[1..]));
    }
    if first == "self" {
        return Some((parent_dir(importer_path).to_owned(), &parts[1..]));
    }
    if first == "super" {
        let dir = parent_dir(importer_path);
        let parent = dir.rsplit_once('/').map_or("", |(path, _)| path);
        return Some((parent.to_owned(), &parts[1..]));
    }
    Some((crate_src_root(importer_path, files), parts))
}

fn resolve_rust_joined(
    base_dir: &str,
    rest: &[&str],
    files: &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> Option<String> {
    for prefix_len in (1..=rest.len()).rev() {
        let joined = rest[..prefix_len].join("/");
        let as_file = join_rel(base_dir, RelPath(&format!("{joined}.rs")));
        if files.contains_key(&as_file) {
            return Some(as_file);
        }
        let as_mod = join_rel(base_dir, RelPath(&format!("{joined}/mod.rs")));
        if files.contains_key(&as_mod) {
            return Some(as_mod);
        }
    }
    None
}

fn crate_src_root(
    importer_path: &str,
    files: &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> String {
    let mut cur = importer_path
        .rsplit_once('/')
        .map_or("", |(parent, _)| parent);
    loop {
        let lib = join_rel(cur, RelPath("lib.rs"));
        let main = join_rel(cur, RelPath("main.rs"));
        if files.contains_key(&lib) || files.contains_key(&main) {
            return cur.to_owned();
        }
        if cur.is_empty() {
            return String::new();
        }
        cur = cur.rsplit_once('/').map_or("", |(parent, _)| parent);
    }
}

fn resolve_relative_js_import(
    parsed: &ParsedFile,
    target: &str,
    files: &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> Option<String> {
    if !target.starts_with("./") && !target.starts_with("../") {
        return None;
    }
    let normalized = normalize_rel(parent_dir(&parsed.path), RelPath(target));
    [
        normalized.clone(),
        format!("{normalized}.ts"),
        format!("{normalized}.tsx"),
        format!("{normalized}.js"),
        format!("{normalized}.jsx"),
        format!("{normalized}/index.ts"),
        format!("{normalized}/index.tsx"),
        format!("{normalized}/index.js"),
    ]
    .into_iter()
    .find(|candidate| files.contains_key(candidate))
}

fn resolve_python_import(
    parsed: &ParsedFile,
    target: &str,
    files: &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> Option<String> {
    let dots = target.chars().take_while(|ch| *ch == '.').count();
    let rest = &target[dots..];
    let base = python_import_base(&parsed.path, dots);
    let rel_mod = rest.replace('.', "/");
    python_import_candidate((base, &rel_mod), dots, files)
}

fn python_import_candidate(
    field: (&str, &str),
    dots: usize,
    files: &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> Option<String> {
    let (base, rel_mod) = field;
    let search_base = if dots > 0 { base } else { "" };
    let candidate_file = if rel_mod.is_empty() {
        join_rel(search_base, RelPath("__init__.py"))
    } else {
        join_rel(search_base, RelPath(&format!("{rel_mod}.py")))
    };
    if files.contains_key(&candidate_file) {
        return Some(candidate_file);
    }
    if rel_mod.is_empty() {
        return None;
    }
    let pkg_init = join_rel(search_base, RelPath(&format!("{rel_mod}/__init__.py")));
    files.contains_key(&pkg_init).then_some(pkg_init)
}

fn python_import_base(importer_path: &str, dots: usize) -> &str {
    let mut base = parent_dir(importer_path);
    for _ in 1..dots {
        base = parent_dir(base);
    }
    base
}

fn resolve_nix_import(
    parsed: &ParsedFile,
    target: &str,
    files: &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> Option<String> {
    if !target.starts_with("./") && !target.starts_with("../") {
        return None;
    }
    let normalized = normalize_rel(parent_dir(&parsed.path), RelPath(target));
    if files.contains_key(&normalized) {
        return Some(normalized);
    }
    let default_nix = format!("{normalized}/default.nix");
    if files.contains_key(&default_nix) {
        return Some(default_nix);
    }
    None
}

fn parent_dir(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}

/// A repository-relative path fragment joined with slash separators.
#[derive(Clone, Copy, Debug)]
struct RelPath<'a>(&'a str);

fn join_rel(base: &str, tail: RelPath<'_>) -> String {
    if base.is_empty() {
        tail.0.to_owned()
    } else if tail.0.is_empty() {
        base.to_owned()
    } else {
        format!("{base}/{}", tail.0)
    }
}

fn normalize_rel(base_dir: &str, rel: RelPath<'_>) -> String {
    let mut parts: Vec<&str> = if base_dir.is_empty() {
        Vec::new()
    } else {
        base_dir.split('/').collect()
    };
    for seg in rel.0.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// Optional SCIP JSON index (`scip print --json` schema) for cross-file symbol
/// references and trait/interface implementations.
#[derive(Debug, serde::Deserialize)]
pub(crate) struct ScipDocument {
    #[serde(default = "String::new")]
    pub(crate) relative_path: String,
    #[serde(default = "Vec::new")]
    pub(crate) occurrences: Vec<ScipOccurrence>,
    #[serde(default = "Vec::new")]
    pub(crate) symbols: Vec<ScipSymbolInfo>,
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct ScipOccurrence {
    #[serde(default = "Vec::new")]
    pub(crate) range: Vec<u64>,
    #[serde(default = "String::new")]
    pub(crate) symbol: String,
    #[serde(default)]
    pub(crate) symbol_roles: u64,
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct ScipSymbolInfo {
    #[serde(default = "String::new")]
    pub(crate) symbol: String,
    #[serde(default = "Vec::new")]
    pub(crate) relationships: Vec<ScipRelationship>,
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct ScipRelationship {
    #[serde(default = "String::new")]
    pub(crate) symbol: String,
    #[serde(default)]
    pub(crate) is_implementation: bool,
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct ScipIndex {
    #[serde(default = "Vec::new")]
    pub(crate) documents: Vec<ScipDocument>,
}

/// Parse SCIP JSON and resolve cross-file `implements`, `imports`, and `calls`
/// edges against `symbols_by_file` and `table`.
pub(crate) fn extract_scip_edges(
    scip_json: &str,
    symbols_by_file: &std::collections::BTreeMap<String, Vec<ParsedSymbol>>,
    table: &RepoSymbolTable,
) -> Result<Vec<ResolvedEdge>, String> {
    let index: ScipIndex =
        serde_json::from_str(scip_json).map_err(|error| format!("invalid SCIP JSON: {error}"))?;
    let def_map = scip_definition_map(&index, symbols_by_file, table);
    let mut edges = std::collections::BTreeSet::new();
    for doc in &index.documents {
        collect_scip_document_edges(doc, table, symbols_by_file, &def_map, &mut edges);
    }
    Ok(edges.into_iter().collect())
}

fn collect_scip_document_edges(
    doc: &ScipDocument,
    table: &RepoSymbolTable,
    symbols_by_file: &std::collections::BTreeMap<String, Vec<ParsedSymbol>>,
    def_map: &std::collections::BTreeMap<&str, mneme_core::RecordId>,
    edges: &mut std::collections::BTreeSet<ResolvedEdge>,
) {
    let Some(&file_id) = table.files.get(&doc.relative_path) else {
        return;
    };
    collect_scip_symbol_edges(doc, def_map, edges);
    let context = ScipOccurrenceContext {
        doc,
        file_id,
        symbols_by_file,
        table,
        def_map,
    };
    collect_scip_occurrence_edges(&context, edges);
}

/// Map each SCIP definition symbol to the indexed symbol it names.
fn scip_definition_map<'a>(
    index: &'a ScipIndex,
    symbols_by_file: &std::collections::BTreeMap<String, Vec<ParsedSymbol>>,
    table: &RepoSymbolTable,
) -> std::collections::BTreeMap<&'a str, mneme_core::RecordId> {
    index
        .documents
        .iter()
        .filter_map(|doc| {
            symbols_by_file
                .get(&doc.relative_path)
                .map(|syms| (doc, syms))
        })
        .flat_map(|(doc, file_syms)| {
            let by_qname = table.by_file_qname.get(&doc.relative_path);
            doc.occurrences
                .iter()
                .filter_map(move |occ| scip_occurrence_definition(occ, file_syms, by_qname))
        })
        .collect()
}

fn scip_occurrence_definition<'a>(
    occ: &'a ScipOccurrence,
    file_syms: &[ParsedSymbol],
    by_qname: Option<&std::collections::BTreeMap<String, IndexedSymbolRef>>,
) -> Option<(&'a str, mneme_core::RecordId)> {
    if (occ.symbol_roles & 1) == 0 {
        return None;
    }
    let line1 = occ.range.first().copied()?.saturating_add(1);
    let matched = file_syms
        .iter()
        .find(|symbol| line1 >= symbol.start_line && line1 <= symbol.end_line)?;
    let record = by_qname?.get(&matched.qualified_name)?;
    Some((occ.symbol.as_str(), record.record_id))
}

fn collect_scip_symbol_edges(
    doc: &ScipDocument,
    def_map: &std::collections::BTreeMap<&str, mneme_core::RecordId>,
    edges: &mut std::collections::BTreeSet<ResolvedEdge>,
) {
    for info in &doc.symbols {
        let Some(&src_id) = def_map.get(info.symbol.as_str()) else {
            continue;
        };
        for rel in &info.relationships {
            push_scip_relationship_edge(doc, def_map, src_id, rel, edges);
        }
    }
}

fn push_scip_relationship_edge(
    doc: &ScipDocument,
    def_map: &std::collections::BTreeMap<&str, mneme_core::RecordId>,
    src_id: mneme_core::RecordId,
    rel: &ScipRelationship,
    edges: &mut std::collections::BTreeSet<ResolvedEdge>,
) {
    if !rel.is_implementation {
        return;
    }
    let Some(&dst_id) = def_map.get(rel.symbol.as_str()) else {
        return;
    };
    if src_id != dst_id {
        edges.insert(ResolvedEdge {
            relation_type: "implements",
            from: src_id,
            to: dst_id,
            origin_file: doc.relative_path.clone(),
        });
    }
}

struct ScipOccurrenceContext<'a, 'k> {
    doc: &'a ScipDocument,
    file_id: mneme_core::RecordId,
    symbols_by_file: &'a std::collections::BTreeMap<String, Vec<ParsedSymbol>>,
    table: &'a RepoSymbolTable,
    def_map: &'a std::collections::BTreeMap<&'k str, mneme_core::RecordId>,
}

fn collect_scip_occurrence_edges(
    context: &ScipOccurrenceContext<'_, '_>,
    edges: &mut std::collections::BTreeSet<ResolvedEdge>,
) {
    let file_syms = context
        .symbols_by_file
        .get(&context.doc.relative_path)
        .map(Vec::as_slice);
    for occ in &context.doc.occurrences {
        let Some((dst_id, enclosing_id)) = scip_occurrence_target(context, file_syms, occ) else {
            continue;
        };
        if enclosing_id != dst_id {
            push_scip_occurrence_edge(context, occ, enclosing_id, dst_id, edges);
        }
    }
}

fn scip_occurrence_target(
    context: &ScipOccurrenceContext<'_, '_>,
    file_syms: Option<&[ParsedSymbol]>,
    occ: &ScipOccurrence,
) -> Option<(mneme_core::RecordId, mneme_core::RecordId)> {
    if (occ.symbol_roles & 1) != 0 {
        return None;
    }
    let dst_id = *context.def_map.get(occ.symbol.as_str())?;
    let line1 = scip_occurrence_line(occ);
    Some((dst_id, scip_enclosing_id(context, file_syms, line1)))
}

fn push_scip_occurrence_edge(
    context: &ScipOccurrenceContext<'_, '_>,
    occ: &ScipOccurrence,
    enclosing_id: mneme_core::RecordId,
    dst_id: mneme_core::RecordId,
    edges: &mut std::collections::BTreeSet<ResolvedEdge>,
) {
    edges.insert(ResolvedEdge {
        relation_type: scip_occurrence_relation(occ),
        from: enclosing_id,
        to: dst_id,
        origin_file: context.doc.relative_path.clone(),
    });
}

fn scip_occurrence_line(occ: &ScipOccurrence) -> u64 {
    occ.range
        .first()
        .copied()
        .map_or(0, |line| line.saturating_add(1))
}

fn scip_occurrence_relation(occ: &ScipOccurrence) -> &'static str {
    if (occ.symbol_roles & 8) != 0 {
        "imports"
    } else {
        "calls"
    }
}

fn scip_enclosing_id(
    context: &ScipOccurrenceContext<'_, '_>,
    file_syms: Option<&[ParsedSymbol]>,
    line1: u64,
) -> mneme_core::RecordId {
    file_syms
        .and_then(|syms| {
            syms.iter().find(|symbol| {
                matches!(symbol.kind, SymbolKind::Fn | SymbolKind::Test)
                    && line1 >= symbol.start_line
                    && line1 <= symbol.end_line
            })
        })
        .and_then(|symbol| {
            context
                .table
                .by_file_qname
                .get(&context.doc.relative_path)
                .and_then(|by_qname| by_qname.get(&symbol.qualified_name))
        })
        .map_or(context.file_id, |record| record.record_id)
}

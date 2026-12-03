//! Pure Tree-sitter symbol/relation extraction for Rust, TypeScript/JavaScript,
//! Python, and Nix, plus optional SCIP JSON import.

use std::collections::{BTreeMap, BTreeSet};

/// Source language supported by the Tree-sitter indexer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum LanguageKind {
    Rust,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Nix,
    Other,
}

impl LanguageKind {
    /// Classify a repository-relative path by extension.
    pub(crate) fn from_path(path: &str) -> Self {
        const EXTENSIONS: [(&str, LanguageKind); 11] = [
            ("rs", LanguageKind::Rust),
            ("tsx", LanguageKind::Tsx),
            ("ts", LanguageKind::TypeScript),
            ("mts", LanguageKind::TypeScript),
            ("cts", LanguageKind::TypeScript),
            ("js", LanguageKind::JavaScript),
            ("mjs", LanguageKind::JavaScript),
            ("cjs", LanguageKind::JavaScript),
            ("jsx", LanguageKind::JavaScript),
            ("py", LanguageKind::Python),
            ("nix", LanguageKind::Nix),
        ];
        path.rsplit_once('.')
            .and_then(|(_, suffix)| {
                EXTENSIONS.iter().find_map(|(extension, language)| {
                    suffix.eq_ignore_ascii_case(extension).then_some(*language)
                })
            })
            .unwrap_or(Self::Other)
    }

    /// Stable lowercase language tag.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::TypeScript => "typescript",
            Self::Tsx => "tsx",
            Self::JavaScript => "javascript",
            Self::Python => "python",
            Self::Nix => "nix",
            Self::Other => "other",
        }
    }

    /// Canonical media type for the retained source blob.
    pub(crate) const fn media_type(self) -> &'static str {
        match self {
            Self::Rust => "text/rust",
            Self::TypeScript | Self::Tsx => "text/typescript",
            Self::JavaScript => "text/javascript",
            Self::Python => "text/x-python",
            Self::Nix => "text/x-nix",
            Self::Other => "text/plain",
        }
    }
}

/// Extracted code symbol kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum SymbolKind {
    Module,
    Fn,
    Struct,
    Trait,
    Enum,
    Type,
    Test,
}

impl SymbolKind {
    /// Entity-type symbol emitted into Mneme records.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Module => "module",
            Self::Fn => "fn",
            Self::Struct => "struct",
            Self::Trait => "trait",
            Self::Enum => "enum",
            Self::Type => "type",
            Self::Test => "test",
        }
    }
}

/// Extracted symbol visibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Visibility {
    Public,
    Private,
}

impl Visibility {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Private => "private",
        }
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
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

/// Parse `bytes` for `path` using the appropriate Tree-sitter grammar.
pub(crate) fn parse_file(path: &str, bytes: &[u8]) -> Result<ParsedFile, String> {
    let language = LanguageKind::from_path(path);
    if language == LanguageKind::Other {
        return Ok(ParsedFile {
            path: path.to_owned(),
            language,
            symbols: Vec::new(),
            references: Vec::new(),
        });
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Ok(ParsedFile {
            path: path.to_owned(),
            language: LanguageKind::Other,
            symbols: Vec::new(),
            references: Vec::new(),
        });
    };
    let mut parser = tree_sitter::Parser::new();
    let ts_lang: tree_sitter::Language = match language {
        LanguageKind::Rust => tree_sitter_rust::LANGUAGE.into(),
        LanguageKind::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        LanguageKind::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
        LanguageKind::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
        LanguageKind::Python => tree_sitter_python::LANGUAGE.into(),
        LanguageKind::Nix => tree_sitter_nix::LANGUAGE.into(),
        LanguageKind::Other => {
            return Err(format!("no tree-sitter grammar for {path}"));
        }
    };
    parser
        .set_language(&ts_lang)
        .map_err(|error| format!("tree-sitter language init failed for {path}: {error}"))?;
    let tree = parser
        .parse(bytes, None)
        .ok_or_else(|| format!("tree-sitter failed to parse {path}"))?;

    let mut ctx = ExtractCtx {
        source: text,
        symbols: Vec::new(),
        references: Vec::new(),
        seen_symbols: BTreeSet::new(),
    };
    let root = tree.root_node();
    match language {
        LanguageKind::Rust => extract_rust(
            &mut ctx,
            root,
            RustExtract {
                prefix: &[],
                parent_qualified: None,
                scope: TestScope::Normal,
                is_test_attr: false,
                is_cfg_test: false,
            },
        ),
        LanguageKind::TypeScript | LanguageKind::Tsx | LanguageKind::JavaScript => {
            extract_ts_js(&mut ctx, root, &[], None, Visibility::Private);
        }
        LanguageKind::Python => extract_python(&mut ctx, root, &[], None),
        LanguageKind::Nix => extract_nix(&mut ctx, root, &[]),
        LanguageKind::Other => {}
    }

    Ok(ParsedFile {
        path: path.to_owned(),
        language,
        symbols: ctx.symbols,
        references: dedup_refs(ctx.references),
    })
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
    seen_symbols: BTreeSet<(String, String)>,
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
        let start_byte = u64::try_from(spec.node.start_byte()).ok()?;
        let end_excl = u64::try_from(spec.node.end_byte()).ok()?;
        if end_excl <= start_byte {
            return None;
        }
        let end_byte_inclusive = end_excl.checked_sub(1)?;
        let start_line = u64::try_from(spec.node.start_position().row)
            .ok()?
            .checked_add(1)?;
        let end_line = u64::try_from(spec.node.end_position().row)
            .ok()?
            .checked_add(1)?;

        let qualified_name = if spec.prefix.is_empty() {
            spec.name.clone()
        } else {
            format!("{}::{}", spec.prefix.join("::"), spec.name)
        };
        let key = (spec.kind.as_str().to_owned(), qualified_name.clone());
        if !self.seen_symbols.insert(key) {
            return Some(qualified_name);
        }
        self.symbols.push(ParsedSymbol {
            kind: spec.kind,
            name: spec.name,
            qualified_name: qualified_name.clone(),
            parent_qualified: spec.parent_qualified,
            visibility: spec.visibility,
            start_byte,
            end_byte_inclusive,
            start_line,
            end_line,
        });
        Some(qualified_name)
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

fn extract_rust(ctx: &mut ExtractCtx<'_>, container: tree_sitter::Node<'_>, env: RustExtract<'_>) {
    let mut cursor = container.walk();
    let children: Vec<tree_sitter::Node<'_>> = container.children(&mut cursor).collect();
    let mut pending_attrs: Vec<&str> = Vec::with_capacity(children.len());

    for node in children {
        if node.kind() == "attribute_item" {
            pending_attrs.push(ctx.slice(node));
            continue;
        }
        let attrs = std::mem::take(&mut pending_attrs);
        let node_env = RustExtract {
            is_test_attr: attrs.iter().any(|attr| rust_attr_is_test(attr)),
            is_cfg_test: attrs.iter().any(|attr| rust_attr_is_cfg_test(attr)),
            ..env
        };

        match node.kind() {
            "mod_item" => extract_rust_mod(ctx, node, node_env),
            "function_item" | "function_signature_item" => {
                extract_rust_function(ctx, node, node_env);
            }
            "struct_item" => extract_rust_struct(ctx, node, node_env),
            "trait_item" => extract_rust_trait(ctx, node, node_env),
            "enum_item" => extract_rust_enum(ctx, node, node_env),
            "type_item" => extract_rust_type(ctx, node, node_env),
            "impl_item" => extract_rust_impl(ctx, node, node_env),
            "use_declaration" => extract_rust_use(ctx, node, node_env),
            _ => {}
        }
    }
}

fn extract_rust_mod(ctx: &mut ExtractCtx<'_>, node: tree_sitter::Node<'_>, env: RustExtract<'_>) {
    let vis = rust_visibility(ctx, node);
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = ctx.slice(name_node).trim().to_owned();
    if let Some(body) = node.child_by_field_name("body") {
        let qname = ctx.push_symbol(SymbolSpec {
            kind: SymbolKind::Module,
            name: name.clone(),
            prefix: env.prefix,
            parent_qualified: env.parent_qualified.map(str::to_owned),
            visibility: vis,
            node,
        });
        let next_prefix = qualified_push(env.prefix, &name);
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
                parent_qualified: qname.as_deref(),
                scope: next_scope,
                is_test_attr: false,
                is_cfg_test: false,
            },
        );
    } else {
        ctx.push_symbol(SymbolSpec {
            kind: SymbolKind::Module,
            name: name.clone(),
            prefix: env.prefix,
            parent_qualified: env.parent_qualified.map(str::to_owned),
            visibility: vis,
            node,
        });
        ctx.references.push(ParsedReference {
            kind: ReferenceKind::Imports,
            source_symbol: env.parent_qualified.map(str::to_owned),
            source_override: None,
            target: format!("mod::{name}"),
        });
    }
}

fn extract_rust_function(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    env: RustExtract<'_>,
) {
    let vis = rust_visibility(ctx, node);
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = ctx.slice(name_node).trim().to_owned();
    let kind = if env.is_test_attr {
        SymbolKind::Test
    } else {
        SymbolKind::Fn
    };
    let qname = ctx.push_symbol(SymbolSpec {
        kind,
        name,
        prefix: env.prefix,
        parent_qualified: env.parent_qualified.map(str::to_owned),
        visibility: vis,
        node,
    });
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
    if let Some(name_node) = node.child_by_field_name("name") {
        let name = ctx.slice(name_node).trim().to_owned();
        ctx.push_symbol(SymbolSpec {
            kind: SymbolKind::Struct,
            name,
            prefix: env.prefix,
            parent_qualified: env.parent_qualified.map(str::to_owned),
            visibility: vis,
            node,
        });
    }
}

fn extract_rust_trait(ctx: &mut ExtractCtx<'_>, node: tree_sitter::Node<'_>, env: RustExtract<'_>) {
    let vis = rust_visibility(ctx, node);
    if let Some(name_node) = node.child_by_field_name("name") {
        let name = ctx.slice(name_node).trim().to_owned();
        let qname = ctx.push_symbol(SymbolSpec {
            kind: SymbolKind::Trait,
            name: name.clone(),
            prefix: env.prefix,
            parent_qualified: env.parent_qualified.map(str::to_owned),
            visibility: vis,
            node,
        });
        if let Some(body) = node.child_by_field_name("body") {
            let next_prefix = qualified_push(env.prefix, &name);
            extract_rust(
                ctx,
                body,
                RustExtract {
                    prefix: next_prefix.as_slice(),
                    parent_qualified: qname.as_deref(),
                    scope: env.scope,
                    is_test_attr: false,
                    is_cfg_test: false,
                },
            );
        }
    }
}

fn extract_rust_enum(ctx: &mut ExtractCtx<'_>, node: tree_sitter::Node<'_>, env: RustExtract<'_>) {
    let vis = rust_visibility(ctx, node);
    if let Some(name_node) = node.child_by_field_name("name") {
        let name = ctx.slice(name_node).trim().to_owned();
        ctx.push_symbol(SymbolSpec {
            kind: SymbolKind::Enum,
            name,
            prefix: env.prefix,
            parent_qualified: env.parent_qualified.map(str::to_owned),
            visibility: vis,
            node,
        });
    }
}

fn extract_rust_type(ctx: &mut ExtractCtx<'_>, node: tree_sitter::Node<'_>, env: RustExtract<'_>) {
    let vis = rust_visibility(ctx, node);
    if let Some(name_node) = node.child_by_field_name("name") {
        let name = ctx.slice(name_node).trim().to_owned();
        ctx.push_symbol(SymbolSpec {
            kind: SymbolKind::Type,
            name,
            prefix: env.prefix,
            parent_qualified: env.parent_qualified.map(str::to_owned),
            visibility: vis,
            node,
        });
    }
}

fn extract_rust_impl(ctx: &mut ExtractCtx<'_>, node: tree_sitter::Node<'_>, env: RustExtract<'_>) {
    let type_name = node
        .child_by_field_name("type")
        .map(|n| rust_type_head(ctx.slice(n)))
        .unwrap_or_default();
    if let Some(trait_node) = node.child_by_field_name("trait") {
        let trait_name = rust_type_head(ctx.slice(trait_node));
        if !type_name.is_empty() && !trait_name.is_empty() {
            ctx.references.push(ParsedReference {
                kind: ReferenceKind::Implements,
                source_symbol: None,
                source_override: Some(type_name.clone()),
                target: trait_name,
            });
        }
    }
    if let Some(body) = node.child_by_field_name("body")
        && !type_name.is_empty()
    {
        let next_prefix = qualified_push(env.prefix, &type_name);
        extract_rust(
            ctx,
            body,
            RustExtract {
                prefix: next_prefix.as_slice(),
                parent_qualified: Some(type_name.as_str()),
                scope: env.scope,
                is_test_attr: false,
                is_cfg_test: false,
            },
        );
    }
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
    match node.kind() {
        "identifier" | "crate" | "super" | "self" | "metavariable" => {
            let seg = ctx.slice(node).trim();
            if !seg.is_empty() {
                let full = if prefix.is_empty() {
                    seg.to_owned()
                } else {
                    format!("{prefix}::{seg}")
                };
                out.push(full);
            }
        }
        "scoped_identifier" => {
            let text = ctx.slice(node).trim();
            if !text.is_empty() {
                let full = if prefix.is_empty() {
                    text.to_owned()
                } else {
                    format!("{prefix}::{text}")
                };
                out.push(full);
            }
        }
        "use_as_clause" => {
            if let Some(path) = node.child_by_field_name("path") {
                collect_rust_use_paths(ctx, path, prefix, out);
            }
        }
        "scoped_use_list" => {
            let sub_prefix = node
                .child_by_field_name("path")
                .map(|p| {
                    let text = ctx.slice(p).trim();
                    if prefix.is_empty() {
                        text.to_owned()
                    } else {
                        format!("{prefix}::{text}")
                    }
                })
                .unwrap_or_else(|| prefix.to_owned());
            if let Some(list) = node.child_by_field_name("list") {
                collect_rust_use_paths(ctx, list, &sub_prefix, out);
            }
        }
        "use_list" => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                if child.is_named() {
                    collect_rust_use_paths(ctx, child, prefix, out);
                }
            }
        }
        "use_wildcard" => {
            if !prefix.is_empty() {
                out.push(prefix.to_owned());
            }
        }
        _ => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                if child.is_named() {
                    collect_rust_use_paths(ctx, child, prefix, out);
                }
            }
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

fn extract_ts_js(
    ctx: &mut ExtractCtx<'_>,
    container: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
    inherited_vis: Visibility,
) {
    let mut cursor = container.walk();
    for node in container.children(&mut cursor) {
        match node.kind() {
            "export_statement" => {
                if let Some(decl) = node.child_by_field_name("declaration") {
                    extract_ts_js_node(ctx, decl, prefix, parent_qualified, Visibility::Public);
                } else {
                    extract_ts_js(ctx, node, prefix, parent_qualified, Visibility::Public);
                }
            }
            _ => {
                extract_ts_js_node(ctx, node, prefix, parent_qualified, inherited_vis);
            }
        }
    }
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
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = ctx.slice(name_node).trim().to_owned();
    let kind = if name.starts_with("test_") {
        SymbolKind::Test
    } else {
        SymbolKind::Fn
    };
    let qname = ctx.push_symbol(SymbolSpec {
        kind,
        name,
        prefix,
        parent_qualified: parent_qualified.map(str::to_owned),
        visibility: vis,
        node,
    });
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
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() != "variable_declarator" {
            continue;
        }
        let Some(name_node) = child.child_by_field_name("name") else {
            continue;
        };
        let Some(val_node) = child.child_by_field_name("value") else {
            continue;
        };
        if !matches!(
            val_node.kind(),
            "arrow_function" | "function_expression" | "function"
        ) {
            continue;
        }
        let name = ctx.slice(name_node).trim().to_owned();
        let kind = if name.starts_with("test_") {
            SymbolKind::Test
        } else {
            SymbolKind::Fn
        };
        let qname = ctx.push_symbol(SymbolSpec {
            kind,
            name,
            prefix,
            parent_qualified: parent_qualified.map(str::to_owned),
            visibility: vis,
            node: child,
        });
        if let Some(body) = val_node.child_by_field_name("body") {
            collect_ts_js_calls(ctx, body, qname.as_deref());
        }
    }
}

fn extract_ts_class(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
    vis: Visibility,
) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = ctx.slice(name_node).trim().to_owned();
    let qname = ctx.push_symbol(SymbolSpec {
        kind: SymbolKind::Struct,
        name: name.clone(),
        prefix,
        parent_qualified: parent_qualified.map(str::to_owned),
        visibility: vis,
        node,
    });
    extract_ts_heritage(ctx, node, qname.as_deref().unwrap_or(&name));
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    let next_prefix = qualified_push(prefix, &name);
    let mut cursor = body.walk();
    for member in body.children(&mut cursor) {
        if member.kind() != "method_definition" {
            continue;
        }
        let Some(mname) = member.child_by_field_name("name") else {
            continue;
        };
        let method = ctx.slice(mname).trim().to_owned();
        let mqname = ctx.push_symbol(SymbolSpec {
            kind: SymbolKind::Fn,
            name: method,
            prefix: &next_prefix,
            parent_qualified: qname.clone(),
            visibility: vis,
            node: member,
        });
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
        let name = ctx.slice(name_node).trim().to_owned();
        ctx.push_symbol(SymbolSpec {
            kind,
            name,
            prefix,
            parent_qualified: parent_qualified.map(str::to_owned),
            visibility: vis,
            node,
        });
    }
}

fn extract_ts_module(
    ctx: &mut ExtractCtx<'_>,
    node: tree_sitter::Node<'_>,
    prefix: &[String],
    parent_qualified: Option<&str>,
    vis: Visibility,
) {
    if let Some(name_node) = node.child_by_field_name("name") {
        let name = unquote(ctx.slice(name_node));
        let qname = ctx.push_symbol(SymbolSpec {
            kind: SymbolKind::Module,
            name: name.clone(),
            prefix,
            parent_qualified: parent_qualified.map(str::to_owned),
            visibility: vis,
            node,
        });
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
    let Some(func) = call_node.child_by_field_name("function") else {
        return;
    };
    let callee = ctx.slice(func).trim();
    if callee != "test" && callee != "it" {
        return;
    }
    let Some(args) = call_node.child_by_field_name("arguments") else {
        return;
    };
    let mut cursor = args.walk();
    let named: Vec<tree_sitter::Node<'_>> = args
        .children(&mut cursor)
        .filter(tree_sitter::Node::is_named)
        .collect();
    if named.len() >= 2 && named[0].kind() == "string" {
        let test_name = unquote(ctx.slice(named[0]));
        let qname = ctx.push_symbol(SymbolSpec {
            kind: SymbolKind::Test,
            name: test_name,
            prefix,
            parent_qualified: parent_qualified.map(str::to_owned),
            visibility: Visibility::Private,
            node: call_node,
        });
        collect_ts_js_calls(ctx, named[1], qname.as_deref());
    }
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
        match node.kind() {
            "function_definition" => {
                extract_python_function(ctx, node, raw_node, prefix, parent_qualified);
            }
            "class_definition" => {
                extract_python_class(ctx, node, raw_node, prefix, parent_qualified);
            }
            "type_alias_statement" => {
                extract_python_type_alias(ctx, node, prefix, parent_qualified);
            }
            "import_statement" => extract_python_import(ctx, node, parent_qualified),
            "import_from_statement" => extract_python_import_from(ctx, node, parent_qualified),
            _ => {}
        }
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
    let name = ctx.slice(name_node).trim().to_owned();
    let kind = if name.starts_with("test_") {
        SymbolKind::Test
    } else {
        SymbolKind::Fn
    };
    let qname = ctx.push_symbol(SymbolSpec {
        kind,
        name: name.clone(),
        prefix,
        parent_qualified: parent_qualified.map(str::to_owned),
        visibility: python_visibility(&name),
        node: raw_node,
    });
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
    let name = ctx.slice(name_node).trim().to_owned();
    let qname = ctx.push_symbol(SymbolSpec {
        kind: SymbolKind::Struct,
        name: name.clone(),
        prefix,
        parent_qualified: parent_qualified.map(str::to_owned),
        visibility: python_visibility(&name),
        node: raw_node,
    });
    if let Some(supers) = node.child_by_field_name("superclasses") {
        let owner = qname.clone().unwrap_or_else(|| name.clone());
        let mut cursor = supers.walk();
        for sup in supers.children(&mut cursor) {
            if matches!(sup.kind(), "identifier" | "attribute") {
                push_implements_reference(ctx, sup, &owner);
            }
        }
    }
    if let Some(body) = node.child_by_field_name("body") {
        let next_prefix = qualified_push(prefix, &name);
        extract_python(ctx, body, &next_prefix, qname.as_deref());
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

fn push_python_import(ctx: &mut ExtractCtx<'_>, parent_qualified: Option<&str>, target: String) {
    if target.is_empty() {
        return;
    }
    ctx.references.push(ParsedReference {
        kind: ReferenceKind::Imports,
        source_symbol: parent_qualified.map(str::to_owned),
        source_override: None,
        target,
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
            Some(ctx.slice(child).trim().to_owned())
        } else if child.kind() == "aliased_import" {
            child
                .child_by_field_name("name")
                .map(|name| ctx.slice(name).trim().to_owned())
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
        let target = ctx.slice(module).trim().to_owned();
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
    match node.kind() {
        "binding" => {
            let Some(attrpath) = node.child_by_field_name("attrpath") else {
                return;
            };
            let Some(expr) = node.child_by_field_name("expression") else {
                return;
            };
            let name = ctx.slice(attrpath).trim().to_owned();
            let vis = if name.starts_with('_') {
                Visibility::Private
            } else {
                Visibility::Public
            };
            let unwrapped = unwrap_nix_parens(expr);
            match unwrapped.kind() {
                "function_expression" => {
                    let qname = ctx.push_symbol(SymbolSpec {
                        kind: SymbolKind::Fn,
                        name,
                        prefix,
                        parent_qualified: parent_qualified.map(str::to_owned),
                        visibility: vis,
                        node,
                    });
                    collect_nix_calls_and_imports(ctx, unwrapped, qname.as_deref());
                }
                "attrset_expression" | "rec_attrset_expression" | "let_attrset_expression" => {
                    let qname = ctx.push_symbol(SymbolSpec {
                        kind: SymbolKind::Module,
                        name: name.clone(),
                        prefix,
                        parent_qualified: parent_qualified.map(str::to_owned),
                        visibility: vis,
                        node,
                    });
                    let next_prefix = qualified_push(prefix, &name);
                    let mut cursor = unwrapped.walk();
                    for child in unwrapped.children(&mut cursor) {
                        collect_nix_node(ctx, child, &next_prefix, qname.as_deref());
                    }
                }
                _ => {
                    collect_nix_calls_and_imports(ctx, unwrapped, parent_qualified);
                }
            }
        }
        "apply_expression" => {
            collect_nix_calls_and_imports(ctx, node, parent_qualified);
        }
        _ => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                collect_nix_node(ctx, child, prefix, parent_qualified);
            }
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
    pub(crate) files: BTreeMap<String, mneme_core::RecordId>,
    pub(crate) by_file_qname: BTreeMap<String, BTreeMap<String, IndexedSymbolRef>>,
    pub(crate) by_qname: BTreeMap<String, Vec<IndexedSymbolRef>>,
    pub(crate) by_name: BTreeMap<String, Vec<IndexedSymbolRef>>,
}

impl RepoSymbolTable {
    pub(crate) fn build(
        files: BTreeMap<String, mneme_core::RecordId>,
        symbols: Vec<IndexedSymbolRef>,
    ) -> Self {
        let mut by_file_qname: BTreeMap<String, BTreeMap<String, IndexedSymbolRef>> =
            BTreeMap::new();
        for sym in &symbols {
            by_file_qname
                .entry(sym.file_path.clone())
                .or_default()
                .insert(sym.qualified_name.clone(), sym.clone());
        }
        let mut by_qname: BTreeMap<String, Vec<IndexedSymbolRef>> = BTreeMap::new();
        let mut by_name: BTreeMap<String, Vec<IndexedSymbolRef>> = BTreeMap::new();
        for sym in symbols {
            by_qname
                .entry(sym.qualified_name.clone())
                .or_default()
                .push(sym.clone());
            by_name.entry(sym.name.clone()).or_default().push(sym);
        }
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
        let mut edges = BTreeSet::new();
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
        edges: &mut BTreeSet<ResolvedEdge>,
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
        edges: &mut BTreeSet<ResolvedEdge>,
    ) {
        if let Some(target_file) = resolve_import_to_file(parsed, &r.target, &self.files) {
            if let Some(&target_file_id) = self.files.get(&target_file)
                && target_file_id != file_id
            {
                imported_files.push(target_file);
                edges.insert(ResolvedEdge {
                    relation_type: "imports",
                    from: self.reference_source(parsed, r, file_id),
                    to: target_file_id,
                    origin_file: parsed.path.clone(),
                });
            }
            return;
        }
        let Some(target_sym) = self.resolve_symbol(parsed, imported_files.as_slice(), &r.target)
        else {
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
        edges: &mut BTreeSet<ResolvedEdge>,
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
        edges: &mut BTreeSet<ResolvedEdge>,
    ) {
        let Some(src_qname) = r.source_symbol.as_deref() else {
            return;
        };
        let Some(src_sym) = self
            .by_file_qname
            .get(&parsed.path)
            .and_then(|by_qname| by_qname.get(src_qname))
        else {
            return;
        };
        let Some(dst_sym) = self.resolve_symbol(parsed, imported_files, &r.target) else {
            return;
        };
        if src_sym.record_id == dst_sym.record_id {
            return;
        }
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

    fn resolve_implements_edge(
        &self,
        parsed: &ParsedFile,
        imported_files: &[String],
        r: &ParsedReference,
        edges: &mut BTreeSet<ResolvedEdge>,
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
        if let Some(exact) = self
            .by_file_qname
            .get(current_file)
            .and_then(|by_qname| by_qname.get(normalized))
        {
            return Some(exact);
        }
        let short = normalized.rsplit("::").next().unwrap_or(normalized);
        if let Some(local) = self
            .by_file_qname
            .get(current_file)
            .and_then(|by_qname| by_qname.get(short))
        {
            return Some(local);
        }
        if let Some(candidates) = self.by_qname.get(normalized)
            && candidates.len() == 1
        {
            return candidates.first();
        }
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

fn resolve_import_to_file(
    parsed: &ParsedFile,
    target: &str,
    files: &BTreeMap<String, mneme_core::RecordId>,
) -> Option<String> {
    match parsed.language {
        LanguageKind::Rust => resolve_rust_import(parsed, target, files),
        LanguageKind::TypeScript | LanguageKind::Tsx | LanguageKind::JavaScript => {
            resolve_relative_js_import(parsed, target, files)
        }
        LanguageKind::Python => resolve_python_import(parsed, target, files),
        LanguageKind::Nix => resolve_nix_import(parsed, target, files),
        LanguageKind::Other => None,
    }
}

fn resolve_rust_import(
    parsed: &ParsedFile,
    target: &str,
    files: &BTreeMap<String, mneme_core::RecordId>,
) -> Option<String> {
    let importer_path = parsed.path.as_str();
    let dir = parent_dir(importer_path);
    if let Some(mod_name) = target.strip_prefix("mod::") {
        let stem = importer_path
            .rsplit_once('/')
            .map_or(importer_path, |(_, file)| file);
        let mod_base = if stem == "lib.rs" || stem == "main.rs" || stem == "mod.rs" {
            dir.to_owned()
        } else {
            let without_ext = importer_path.strip_suffix(".rs").unwrap_or(importer_path);
            without_ext.to_owned()
        };
        let direct = join_rel(&mod_base, RelPath(&format!("{mod_name}.rs")));
        if files.contains_key(&direct) {
            return Some(direct);
        }
        let nested = join_rel(&mod_base, RelPath(&format!("{mod_name}/mod.rs")));
        if files.contains_key(&nested) {
            return Some(nested);
        }
        return None;
    }

    let parts: Vec<&str> = target.split("::").collect();
    if parts.is_empty() {
        return None;
    }
    let (base_dir, rest) = if parts[0] == "crate" {
        let crate_root = crate_src_root(importer_path, files);
        (crate_root, &parts[1..])
    } else if parts[0] == "self" {
        (dir.to_owned(), &parts[1..])
    } else if parts[0] == "super" {
        let parent = dir.rsplit_once('/').map_or("", |(p, _)| p).to_owned();
        (parent, &parts[1..])
    } else {
        (crate_src_root(importer_path, files), &parts[..])
    };

    for prefix_len in (1..=rest.len()).rev() {
        let joined = rest[..prefix_len].join("/");
        let as_file = join_rel(&base_dir, RelPath(&format!("{joined}.rs")));
        if files.contains_key(&as_file) {
            return Some(as_file);
        }
        let as_mod = join_rel(&base_dir, RelPath(&format!("{joined}/mod.rs")));
        if files.contains_key(&as_mod) {
            return Some(as_mod);
        }
    }
    None
}

fn crate_src_root(importer_path: &str, files: &BTreeMap<String, mneme_core::RecordId>) -> String {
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
    files: &BTreeMap<String, mneme_core::RecordId>,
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
    files: &BTreeMap<String, mneme_core::RecordId>,
) -> Option<String> {
    let dir = parent_dir(&parsed.path);
    let dots = target.chars().take_while(|ch| *ch == '.').count();
    let rest = &target[dots..];
    let mut base = dir;
    if dots > 1 {
        for _ in 1..dots {
            base = parent_dir(base);
        }
    }
    let rel_mod = rest.replace('.', "/");
    let search_base = if dots > 0 { base } else { "" };
    let candidate_file = if rel_mod.is_empty() {
        join_rel(search_base, RelPath("__init__.py"))
    } else {
        join_rel(search_base, RelPath(&format!("{rel_mod}.py")))
    };
    if files.contains_key(&candidate_file) {
        return Some(candidate_file);
    }
    if !rel_mod.is_empty() {
        let pkg_init = join_rel(search_base, RelPath(&format!("{rel_mod}/__init__.py")));
        if files.contains_key(&pkg_init) {
            return Some(pkg_init);
        }
    }
    None
}

fn resolve_nix_import(
    parsed: &ParsedFile,
    target: &str,
    files: &BTreeMap<String, mneme_core::RecordId>,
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
    symbols_by_file: &BTreeMap<String, Vec<ParsedSymbol>>,
    table: &RepoSymbolTable,
) -> Result<Vec<ResolvedEdge>, String> {
    let index: ScipIndex =
        serde_json::from_str(scip_json).map_err(|error| format!("invalid SCIP JSON: {error}"))?;
    let def_map = scip_definition_map(&index, symbols_by_file, table);
    let mut edges = BTreeSet::new();
    for doc in &index.documents {
        let Some(&file_id) = table.files.get(&doc.relative_path) else {
            continue;
        };
        collect_scip_symbol_edges(doc, &def_map, &mut edges);
        collect_scip_occurrence_edges(doc, file_id, symbols_by_file, table, &def_map, &mut edges);
    }
    Ok(edges.into_iter().collect())
}

/// Map each SCIP definition symbol to the indexed symbol it names.
fn scip_definition_map<'a>(
    index: &'a ScipIndex,
    symbols_by_file: &BTreeMap<String, Vec<ParsedSymbol>>,
    table: &RepoSymbolTable,
) -> BTreeMap<&'a str, mneme_core::RecordId> {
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
            doc.occurrences.iter().filter_map(move |occ| {
                if (occ.symbol_roles & 1) == 0 {
                    return None;
                }
                let line = occ.range.first().copied()?;
                let line1 = line.saturating_add(1);
                let matched = file_syms
                    .iter()
                    .find(|s| line1 >= s.start_line && line1 <= s.end_line)?;
                let rec = by_qname?.get(&matched.qualified_name)?;
                Some((occ.symbol.as_str(), rec.record_id))
            })
        })
        .collect()
}

fn collect_scip_symbol_edges(
    doc: &ScipDocument,
    def_map: &BTreeMap<&str, mneme_core::RecordId>,
    edges: &mut BTreeSet<ResolvedEdge>,
) {
    for info in &doc.symbols {
        let Some(&src_id) = def_map.get(info.symbol.as_str()) else {
            continue;
        };
        for rel in &info.relationships {
            if rel.is_implementation
                && let Some(&dst_id) = def_map.get(rel.symbol.as_str())
                && src_id != dst_id
            {
                edges.insert(ResolvedEdge {
                    relation_type: "implements",
                    from: src_id,
                    to: dst_id,
                    origin_file: doc.relative_path.clone(),
                });
            }
        }
    }
}

fn collect_scip_occurrence_edges(
    doc: &ScipDocument,
    file_id: mneme_core::RecordId,
    symbols_by_file: &BTreeMap<String, Vec<ParsedSymbol>>,
    table: &RepoSymbolTable,
    def_map: &BTreeMap<&str, mneme_core::RecordId>,
    edges: &mut BTreeSet<ResolvedEdge>,
) {
    let file_syms = symbols_by_file.get(&doc.relative_path);
    for occ in &doc.occurrences {
        if (occ.symbol_roles & 1) != 0 {
            continue;
        }
        let Some(&dst_id) = def_map.get(occ.symbol.as_str()) else {
            continue;
        };
        let line1 = occ
            .range
            .first()
            .copied()
            .map_or(0, |line| line.saturating_add(1));
        let enclosing_id = file_syms
            .and_then(|syms| {
                syms.iter().find(|s| {
                    matches!(s.kind, SymbolKind::Fn | SymbolKind::Test)
                        && line1 >= s.start_line
                        && line1 <= s.end_line
                })
            })
            .and_then(|s| {
                table
                    .by_file_qname
                    .get(&doc.relative_path)
                    .and_then(|by_qname| by_qname.get(&s.qualified_name))
            })
            .map_or(file_id, |r| r.record_id);
        if enclosing_id == dst_id {
            continue;
        }
        let rel_type = if (occ.symbol_roles & 8) != 0 {
            "imports"
        } else {
            "calls"
        };
        edges.insert(ResolvedEdge {
            relation_type: rel_type,
            from: enclosing_id,
            to: dst_id,
            origin_file: doc.relative_path.clone(),
        });
    }
}

//! Deterministic parser for standalone `.mneme` files and fenced AsciiDoc
//! `[mneme]` declarative DSL blocks.

/// Source location for one DSL statement or diagnostic.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct SourceLoc {
    pub file: String,
    pub line: u64,
    pub col: u64,
}

/// One syntax or validation diagnostic with source span.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Diagnostic {
    pub file: String,
    pub line: u64,
    pub col: u64,
    pub code: String,
    pub message: String,
    pub conflicting_ids: Vec<String>,
    pub minimal_antichains: Vec<Vec<String>>,
}

impl Diagnostic {
    fn boxed_syntax(loc: &SourceLoc, code: &str, message: impl Into<String>) -> Box<Self> {
        Box::new(Self::syntax(loc, code, message))
    }

    pub fn syntax(loc: &SourceLoc, code: &str, message: impl Into<String>) -> Self {
        Self {
            file: loc.file.clone(),
            line: loc.line,
            col: loc.col,
            code: code.to_owned(),
            message: message.into(),
            conflicting_ids: Vec::new(),
            minimal_antichains: Vec::new(),
        }
    }
}

/// Authoring verb for a claim statement.
///
/// Both `Propose` and `Assert` compile to `Lifecycle::Proposed` by default;
/// an explicit `ratify` statement (or explicit ratification gate) is required
/// to emit `Accepted` promotion operations (`#71` non-promotion).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimVerb {
    Propose,
    Assert,
}

/// Requested authority stratum on an `event` declaration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// Each authored authority must map to an explicit commit policy.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum EventAuthority {
    Proposed,
    Accepted,
}

/// One transition inside an `event <id> at <timestamp> { ... }` block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventAction {
    pub kind: mneme_memory::FluentTransitionKind,
    pub subject: String,
    pub predicate: String,
    pub value: mneme_core::Value,
    pub loc: SourceLoc,
}

/// Parsed `.mneme` DSL statement.
#[derive(Clone, Debug, PartialEq, Eq)]
// A grammar addition must be handled by both declaration and compilation.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum Statement {
    Scope {
        scope: String,
        loc: SourceLoc,
    },
    DeclareTrait {
        predicate: String,
        kind: mneme_memory::PredicateTrait,
        loc: SourceLoc,
    },
    Claim {
        verb: ClaimVerb,
        label: Option<String>,
        subject: String,
        predicate: String,
        value: mneme_core::Value,
        valid_time: mneme_core::ValidTime,
        source: Option<String>,
        loc: SourceLoc,
    },
    Ratify {
        target: String,
        actor: Option<String>,
        rationale: Option<String>,
        loc: SourceLoc,
    },
    Defeat {
        label: Option<String>,
        target: String,
        reason: String,
        loc: SourceLoc,
    },
    Event {
        id: String,
        at: mneme_core::Timestamp,
        authority: EventAuthority,
        actions: Vec<EventAction>,
        loc: SourceLoc,
    },
    Rule {
        raw: String,
        rule: mneme_datalog::Rule,
        loc: SourceLoc,
    },
    Extract {
        target: mneme_datalog::TermExpr,
        stratum: mneme_datalog::EpistemicStatus,
        weights: std::collections::BTreeMap<String, u64>,
        loc: SourceLoc,
    },
}

/// Source format selector for DSL parsing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// Every authored source format must map to its own parser boundary.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum SourceFormat {
    Mneme,
    AsciiDoc,
}

impl SourceFormat {
    /// Detect format from a file path extension (`.adoc` / `.asciidoc` vs `.mneme`).
    pub fn from_path(path: &std::path::Path) -> Self {
        match path.extension().and_then(std::ffi::OsStr::to_str) {
            Some("adoc" | "asciidoc") => SourceFormat::AsciiDoc,
            Some(_) | None => SourceFormat::Mneme,
        }
    }
}

/// Borrowed source bytes and their diagnostic identity.
pub struct SourceInput<'a> {
    pub file: &'a str,
    pub text: &'a str,
    pub format: SourceFormat,
}

/// Extract (if AsciiDoc) and deterministically parse all DSL statements.
pub fn parse_source(input: SourceInput<'_>) -> Result<Vec<Statement>, Vec<Diagnostic>> {
    // Every source format selects its parser explicitly; a new format must not
    // silently fall back to the `.mneme` grammar.
    match input.format {
        SourceFormat::Mneme => parse_block(SourceBlock {
            file: input.file,
            text: input.text,
            base_line: 1,
        }),
        SourceFormat::AsciiDoc => parse_asciidoc(input),
    }
}

fn parse_asciidoc(input: SourceInput<'_>) -> Result<Vec<Statement>, Vec<Diagnostic>> {
    let blocks = mneme_doc::extract_dsl_sections(input.text)
        .map_err(|diag| vec![section_diagnostic(input.file, diag)])?;
    let mut parsed = Ok(Vec::with_capacity(blocks.len()));
    for block in blocks {
        let next = parse_block(SourceBlock {
            file: input.file,
            text: block.content.as_str(),
            base_line: block.start_line,
        });
        parsed = combine_blocks(parsed, next);
    }
    parsed
}

fn combine_blocks(
    earlier: Result<Vec<Statement>, Vec<Diagnostic>>,
    next: Result<Vec<Statement>, Vec<Diagnostic>>,
) -> Result<Vec<Statement>, Vec<Diagnostic>> {
    match (earlier, next) {
        (Ok(mut statements), Ok(mut more)) => {
            statements.append(&mut more);
            Ok(statements)
        }
        (Err(mut diagnostics), Err(mut more)) => {
            diagnostics.append(&mut more);
            Err(diagnostics)
        }
        // Once any block fails, later blocks can contribute only diagnostics.
        (Err(diagnostics), Ok(_)) | (Ok(_), Err(diagnostics)) => Err(diagnostics),
    }
}

fn section_diagnostic(file: &str, diag: mneme_doc::Diagnostic) -> Diagnostic {
    Diagnostic {
        file: file.to_owned(),
        line: diag.line as u64,
        col: diag.column as u64,
        code: diag.code.to_owned(),
        message: diag.message,
        conflicting_ids: Vec::new(),
        minimal_antichains: Vec::new(),
    }
}

/// One source slice with its display path and the line number of its first line.
#[derive(Clone, Copy)]
struct SourceBlock<'a> {
    file: &'a str,
    text: &'a str,
    base_line: u64,
}

impl SourceBlock<'_> {
    fn loc_at(&self, line_index: usize) -> SourceLoc {
        SourceLoc {
            file: self.file.to_owned(),
            line: self.base_line.saturating_add(line_index as u64),
            col: 1,
        }
    }
}

fn parse_block(block: SourceBlock<'_>) -> Result<Vec<Statement>, Vec<Diagnostic>> {
    let lines: Vec<&str> = block.text.lines().collect();
    let mut statements = Vec::with_capacity(lines.len());
    let mut errors = Vec::new();
    let mut idx: usize = 0;

    while idx < lines.len() {
        let raw = strip_line_comment(lines[idx]).trim();
        if raw.is_empty() {
            idx = idx.saturating_add(1);
            continue;
        }
        let (parsed, next_idx) = parse_statement_at(&lines, idx, raw, block);
        push_parsed(parsed, &mut statements, &mut errors);
        idx = next_idx;
    }

    statements_or_errors(statements, errors)
}

fn parse_statement_at(
    lines: &[&str],
    idx: usize,
    raw: &str,
    block: SourceBlock<'_>,
) -> (Result<Statement, Box<Diagnostic>>, usize) {
    if is_event_start(raw) {
        return match parse_event_statement(lines, idx, block.base_line, block.file) {
            Ok((statement, next_idx)) => (Ok(statement), next_idx),
            Err((diagnostic, next_idx)) => (Err(diagnostic), next_idx),
        };
    }
    let loc = block.loc_at(idx);
    (
        parse_single_line_statement(raw, &loc),
        idx.saturating_add(1),
    )
}

fn is_event_start(raw: &str) -> bool {
    raw.starts_with("event ") || raw == "event"
}

fn push_parsed(
    parsed: Result<Statement, Box<Diagnostic>>,
    statements: &mut Vec<Statement>,
    errors: &mut Vec<Diagnostic>,
) {
    match parsed {
        Ok(statement) => statements.push(statement),
        Err(diagnostic) => errors.push(*diagnostic),
    }
}

fn statements_or_errors(
    statements: Vec<Statement>,
    errors: Vec<Diagnostic>,
) -> Result<Vec<Statement>, Vec<Diagnostic>> {
    if errors.is_empty() {
        Ok(statements)
    } else {
        Err(errors)
    }
}

fn strip_line_comment(line: &str) -> &str {
    match find_comment_start(line) {
        Some(comment_start) => &line[..comment_start],
        None => line,
    }
}

fn find_comment_start(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut is_in_quote = false;
    let mut is_escaped = false;
    let mut idx = 0_usize;
    while idx < bytes.len() {
        debug_assert!(idx < bytes.len());
        debug_assert!(is_in_quote || !is_escaped);
        let ch = bytes[idx];
        if is_in_quote {
            if is_escaped {
                is_escaped = false;
            } else if ch == b'\\' {
                is_escaped = true;
            } else if ch == b'"' {
                is_in_quote = false;
            }
            idx = idx.saturating_add(1);
            continue;
        }
        if ch == b'"' {
            is_in_quote = true;
            idx = idx.saturating_add(1);
            continue;
        }
        if ch == b'#' {
            return Some(idx);
        }
        if ch == b'/' && bytes.get(idx.saturating_add(1)) == Some(&b'/') {
            return Some(idx);
        }
        idx = idx.saturating_add(1);
    }
    None
}

fn parse_single_line_statement(raw: &str, loc: &SourceLoc) -> Result<Statement, Box<Diagnostic>> {
    if let Some(rest) = raw.strip_prefix("rule ") {
        return parse_rule_statement(rest.trim(), loc);
    }
    if let Some(rest) = raw.strip_prefix("extract ") {
        return parse_extract_statement(rest.trim(), loc);
    }
    parse_keyword_statement(&tokenize(raw, loc)?, loc)
}

fn parse_keyword_statement(
    tokens: &[Token],
    loc: &SourceLoc,
) -> Result<Statement, Box<Diagnostic>> {
    let Some(first) = tokens.first() else {
        return Err(empty_statement(loc));
    };
    match first.as_str() {
        "scope" => parse_scope(tokens, loc),
        "declare" => parse_declare(tokens, loc),
        "propose" => parse_claim(ClaimVerb::Propose, tokens, loc),
        "assert" => parse_claim(ClaimVerb::Assert, tokens, loc),
        "ratify" => parse_ratify(tokens, loc),
        "defeat" => parse_defeat(tokens, loc),
        other => Err(unknown_statement(other, loc)),
    }
}

fn empty_statement(loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(loc, "empty-statement", "empty statement")
}

fn unknown_statement(keyword: &str, loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(
        loc,
        "unknown-statement",
        format!("unknown DSL statement keyword `{keyword}`"),
    )
}

fn parse_scope(tokens: &[Token], loc: &SourceLoc) -> Result<Statement, Box<Diagnostic>> {
    let scope_text = parse_scope_text(tokens, loc)?;
    Ok(Statement::Scope {
        scope: scope_text,
        loc: loc.clone(),
    })
}

fn parse_scope_text(tokens: &[Token], loc: &SourceLoc) -> Result<String, Box<Diagnostic>> {
    if tokens.len() != 2 {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-scope",
            "expected `scope <class:local>`",
        ));
    }
    let scope_text = tokens[1].as_str().to_owned();
    if parse_scope_str(&scope_text).is_err() {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-scope",
            format!("invalid scope identifier `{scope_text}` (expected `class:local`)"),
        ));
    }
    Ok(scope_text)
}

pub fn parse_scope_str(text: &str) -> Result<mneme_core::ScopeId, String> {
    let Some((class_str, local)) = text.split_once(':') else {
        return Err(format!("invalid scope `{text}`: expected `class:local`"));
    };
    let class = match class_str {
        "workspace" => mneme_core::ScopeClass::Workspace,
        "project" => mneme_core::ScopeClass::Project,
        "user" => mneme_core::ScopeClass::User,
        "agent" => mneme_core::ScopeClass::Agent,
        "task" => mneme_core::ScopeClass::Task,
        "hypothetical" | "hypothesis" => mneme_core::ScopeClass::Hypothesis,
        other => return Err(format!("unknown scope class `{other}`")),
    };
    mneme_core::ScopeId::new(class, local).map_err(|err| err.to_string())
}

fn parse_declare(tokens: &[Token], loc: &SourceLoc) -> Result<Statement, Box<Diagnostic>> {
    if tokens.len() != 3 {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-declaration",
            "expected `declare functional <predicate>` or `declare inertial <predicate>`",
        ));
    }
    let kind = parse_predicate_trait(tokens[1].as_str(), loc)?;
    let predicate = parse_declared_predicate(tokens[2].as_str(), loc)?;
    Ok(Statement::DeclareTrait {
        predicate,
        kind,
        loc: loc.clone(),
    })
}

fn parse_predicate_trait(
    raw: &str,
    loc: &SourceLoc,
) -> Result<mneme_memory::PredicateTrait, Box<Diagnostic>> {
    let Some(kind) = mneme_memory::PredicateTrait::parse(raw) else {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-declaration",
            format!("unknown predicate trait `{raw}` (expected `functional` or `inertial`)"),
        ));
    };
    Ok(kind)
}

fn parse_declared_predicate(raw: &str, loc: &SourceLoc) -> Result<String, Box<Diagnostic>> {
    let predicate = raw.trim().to_owned();
    if predicate.is_empty() {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-declaration",
            "declared predicate name must not be empty",
        ));
    }
    Ok(predicate)
}

struct ClaimOperands {
    subject: String,
    predicate: String,
    value: mneme_core::Value,
    next_pos: usize,
}

struct ClaimClauses {
    valid_time: mneme_core::ValidTime,
    source: Option<String>,
}

impl ClaimClauses {
    fn new() -> Self {
        Self {
            valid_time: mneme_core::ValidTime::always(),
            source: None,
        }
    }

    fn parse(tokens: &[Token], mut pos: usize, loc: &SourceLoc) -> Result<Self, Box<Diagnostic>> {
        let mut clauses = Self::new();
        while pos < tokens.len() {
            pos = clauses.parse_one(tokens, pos, loc)?;
        }
        Ok(clauses)
    }

    fn parse_one(
        &mut self,
        tokens: &[Token],
        pos: usize,
        loc: &SourceLoc,
    ) -> Result<usize, Box<Diagnostic>> {
        match tokens[pos].as_str() {
            "valid" => {
                self.valid_time = parse_valid_clause(tokens, pos, loc)?;
                Ok(pos.saturating_add(2))
            }
            "source" => {
                self.source = Some(parse_source_clause(tokens, pos, loc)?);
                Ok(pos.saturating_add(2))
            }
            other => Err(claim_clause_error(other, loc)),
        }
    }
}

fn parse_claim(
    verb: ClaimVerb,
    tokens: &[Token],
    loc: &SourceLoc,
) -> Result<Statement, Box<Diagnostic>> {
    let mut pos: usize = 1;
    let label = parse_claim_label(tokens, &mut pos, loc)?;
    let operands = parse_claim_operands(tokens, pos, loc)?;
    let clauses = ClaimClauses::parse(tokens, operands.next_pos, loc)?;
    Ok(Statement::Claim {
        verb,
        label,
        subject: operands.subject,
        predicate: operands.predicate,
        value: operands.value,
        valid_time: clauses.valid_time,
        source: clauses.source,
        loc: loc.clone(),
    })
}

fn take_optional_label<'a>(tokens: &'a [Token], pos: &mut usize) -> Option<&'a str> {
    let token = tokens.get(*pos)?;
    if token.is_quoted {
        return None;
    }
    let label = token.text.strip_suffix(':')?;
    *pos = (*pos).saturating_add(1);
    Some(label)
}

fn parse_claim_label(
    tokens: &[Token],
    pos: &mut usize,
    loc: &SourceLoc,
) -> Result<Option<String>, Box<Diagnostic>> {
    let Some(label) = take_optional_label(tokens, pos) else {
        return Ok(None);
    };
    if label.is_empty() {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-label",
            "claim label must not be empty",
        ));
    }
    Ok(Some(label.to_owned()))
}

fn parse_claim_operands(
    tokens: &[Token],
    pos: usize,
    loc: &SourceLoc,
) -> Result<ClaimOperands, Box<Diagnostic>> {
    let rest = tokens.get(pos..).unwrap_or_default();
    if rest.len() < 3 {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-claim",
            missing_claim_operand(rest.len()),
        ));
    }
    Ok(ClaimOperands {
        subject: rest[0].text.clone(),
        predicate: rest[1].text.clone(),
        value: token_to_value(&rest[2]),
        next_pos: pos.saturating_add(3),
    })
}

fn missing_claim_operand(available: usize) -> &'static str {
    match available {
        0 => {
            "expected `<verb> [label:] <subject> <predicate> <object> [valid <start>..<end>] [source <ref>]`"
        }
        1 => "claim is missing predicate and object",
        _ => "claim is missing object value",
    }
}

fn claim_clause_error(token: &str, loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(
        loc,
        "unexpected-token",
        format!("unexpected token `{token}` in claim statement"),
    )
}

fn parse_valid_clause(
    tokens: &[Token],
    pos: usize,
    loc: &SourceLoc,
) -> Result<mneme_core::ValidTime, Box<Diagnostic>> {
    let Some(range_token) = tokens.get(pos.saturating_add(1)) else {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-valid-time",
            "`valid` clause requires `<start>..<end>`",
        ));
    };
    parse_valid_range(range_token.as_str(), loc)
}

fn parse_source_clause(
    tokens: &[Token],
    pos: usize,
    loc: &SourceLoc,
) -> Result<String, Box<Diagnostic>> {
    let Some(source_token) = tokens.get(pos.saturating_add(1)) else {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-source",
            "`source` clause requires a reference",
        ));
    };
    Ok(source_token.text.clone())
}

struct RatifyOptions {
    actor: Option<String>,
    rationale: Option<String>,
}

impl RatifyOptions {
    fn parse(tokens: &[Token], loc: &SourceLoc) -> Result<Self, Box<Diagnostic>> {
        let mut options = Self {
            actor: None,
            rationale: None,
        };
        let mut pos: usize = 2;
        while pos < tokens.len() {
            pos = options.parse_one(tokens, pos, loc)?;
        }
        Ok(options)
    }

    fn parse_one(
        &mut self,
        tokens: &[Token],
        pos: usize,
        loc: &SourceLoc,
    ) -> Result<usize, Box<Diagnostic>> {
        match tokens[pos].as_str() {
            "by" => {
                self.actor = Some(parse_ratify_actor(tokens, pos, loc)?);
                Ok(pos.saturating_add(2))
            }
            "because" => {
                self.rationale = Some(parse_ratify_rationale(tokens, pos, loc)?);
                Ok(pos.saturating_add(2))
            }
            other => Err(Diagnostic::boxed_syntax(
                loc,
                "unexpected-token",
                format!("unexpected token `{other}` in `ratify` statement"),
            )),
        }
    }
}

fn parse_ratify_actor(
    tokens: &[Token],
    pos: usize,
    loc: &SourceLoc,
) -> Result<String, Box<Diagnostic>> {
    parse_ratify_value(tokens, pos, loc, "`by` clause requires an actor name")
}

fn parse_ratify_rationale(
    tokens: &[Token],
    pos: usize,
    loc: &SourceLoc,
) -> Result<String, Box<Diagnostic>> {
    parse_ratify_value(tokens, pos, loc, "`because` clause requires a rationale")
}

fn parse_ratify_value(
    tokens: &[Token],
    pos: usize,
    loc: &SourceLoc,
    missing_message: &str,
) -> Result<String, Box<Diagnostic>> {
    let Some(value) = tokens.get(pos.saturating_add(1)) else {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-ratify",
            missing_message,
        ));
    };
    Ok(value.text.clone())
}

fn parse_ratify(tokens: &[Token], loc: &SourceLoc) -> Result<Statement, Box<Diagnostic>> {
    if tokens.len() < 2 {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-ratify",
            "expected `ratify <target> [by <actor>] [because <rationale>]`",
        ));
    }
    let target = tokens[1].text.clone();
    let options = RatifyOptions::parse(tokens, loc)?;
    Ok(Statement::Ratify {
        target,
        actor: options.actor,
        rationale: options.rationale,
        loc: loc.clone(),
    })
}

fn parse_defeat(tokens: &[Token], loc: &SourceLoc) -> Result<Statement, Box<Diagnostic>> {
    let mut pos: usize = 1;
    let label = take_optional_label(tokens, &mut pos).map(str::to_owned);
    let (target, reason) = parse_defeat_relation(tokens, pos, loc)?;
    Ok(Statement::Defeat {
        label,
        target,
        reason,
        loc: loc.clone(),
    })
}

fn parse_defeat_relation(
    tokens: &[Token],
    pos: usize,
    loc: &SourceLoc,
) -> Result<(String, String), Box<Diagnostic>> {
    let rest = tokens.get(pos..).unwrap_or_default();
    if rest.is_empty() {
        return Err(missing_defeat_part(0, loc));
    }
    if rest.len() < 2 {
        return Err(missing_defeat_part(1, loc));
    }
    let keyword = rest[1].as_str();
    if keyword != "because" {
        return Err(unexpected_defeat_keyword(keyword, loc));
    }
    if rest.len() < 3 {
        return Err(missing_defeat_part(2, loc));
    }
    ensure_defeat_tail(tokens, pos, loc)?;
    Ok((rest[0].text.clone(), rest[2].text.clone()))
}

fn unexpected_defeat_keyword(keyword: &str, loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(
        loc,
        "invalid-defeat",
        format!("expected `because`, found `{keyword}`"),
    )
}

fn missing_defeat_part(available: usize, loc: &SourceLoc) -> Box<Diagnostic> {
    let message = match available {
        0 => "expected `defeat [label:] <target> because <reason_ref>`",
        1 => "expected `because <reason_ref>` in `defeat` statement",
        _ => "missing reason reference after `because`",
    };
    Diagnostic::boxed_syntax(loc, "invalid-defeat", message)
}

fn ensure_defeat_tail(
    tokens: &[Token],
    pos: usize,
    loc: &SourceLoc,
) -> Result<(), Box<Diagnostic>> {
    if tokens.len() == pos.saturating_add(3) {
        Ok(())
    } else {
        Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-defeat",
            "unexpected trailing tokens in `defeat` statement",
        ))
    }
}

struct EventHeader {
    id: String,
    at: mneme_core::Timestamp,
    authority: EventAuthority,
}

fn parse_event_statement(
    lines: &[&str],
    start_idx: usize,
    base_line: u64,
    file: &str,
) -> Result<(Statement, usize), (Box<Diagnostic>, usize)> {
    let loc = line_loc(file, base_line.saturating_add(start_idx as u64));
    let (combined, scan) = combine_event_lines(lines, start_idx, &loc)?;
    let (header_raw, body_raw) = split_event_text(&combined, &loc, scan)?;
    let header = parse_event_header(header_raw, &loc, scan)?;
    let actions = parse_event_actions(body_raw, &loc, scan)?;
    Ok((
        Statement::Event {
            id: header.id,
            at: header.at,
            authority: header.authority,
            actions,
            loc,
        },
        scan,
    ))
}

fn line_loc(file: &str, line: u64) -> SourceLoc {
    SourceLoc {
        file: file.to_owned(),
        line,
        col: 1,
    }
}

fn combine_event_lines(
    lines: &[&str],
    start_idx: usize,
    loc: &SourceLoc,
) -> Result<(String, usize), (Box<Diagnostic>, usize)> {
    let mut combined = String::new();
    let (has_found_close, scan) = scan_event_lines(lines, start_idx, &mut combined);
    if !has_found_close {
        return Err(unclosed_event_block(loc, scan));
    }
    Ok((combined, scan))
}

fn scan_event_lines(lines: &[&str], start_idx: usize, combined: &mut String) -> (bool, usize) {
    let mut scan = start_idx;
    while scan < lines.len() {
        let stripped = strip_line_comment(lines[scan]).trim();
        append_event_line(combined, stripped);
        scan = scan.saturating_add(1);
        if combined.contains('}') {
            return (true, scan);
        }
    }
    (false, scan)
}

fn append_event_line(combined: &mut String, line: &str) {
    if !combined.is_empty() {
        combined.push(' ');
    }
    combined.push_str(line);
}

fn split_event_text<'a>(
    combined: &'a str,
    loc: &SourceLoc,
    scan: usize,
) -> Result<(&'a str, &'a str), (Box<Diagnostic>, usize)> {
    let Some((header_raw, body_and_tail)) = combined.split_once('{') else {
        return Err(invalid_event_block(loc, scan));
    };
    let Some((body_raw, tail_raw)) = body_and_tail.split_once('}') else {
        return Err(unclosed_event_close(loc, scan));
    };
    ensure_event_tail_empty(tail_raw, loc, scan)?;
    Ok((header_raw, body_raw))
}

fn ensure_event_tail_empty(
    tail_raw: &str,
    loc: &SourceLoc,
    scan: usize,
) -> Result<(), (Box<Diagnostic>, usize)> {
    if tail_raw.trim().is_empty() {
        Ok(())
    } else {
        Err(event_tail_error(loc, scan))
    }
}

fn parse_event_header(
    header_raw: &str,
    loc: &SourceLoc,
    scan: usize,
) -> Result<EventHeader, (Box<Diagnostic>, usize)> {
    let tokens = tokenize(header_raw.trim(), loc).map_err(|diagnostic| (diagnostic, scan))?;
    ensure_event_header_prefix(&tokens, loc, scan)?;
    let id = tokens[1].text.clone();
    let at = parse_timestamp(tokens[3].as_str(), loc).map_err(|diagnostic| (diagnostic, scan))?;
    let authority = parse_event_authority(tokens.get(4).map(Token::as_str), loc, scan)?;
    ensure_event_header_width(&tokens, loc, scan)?;
    Ok(EventHeader { id, at, authority })
}

fn ensure_event_header_prefix(
    tokens: &[Token],
    loc: &SourceLoc,
    scan: usize,
) -> Result<(), (Box<Diagnostic>, usize)> {
    if tokens.len() < 4 || tokens[2].as_str() != "at" {
        return Err(event_header_error(loc, scan));
    }
    Ok(())
}

fn ensure_event_header_width(
    tokens: &[Token],
    loc: &SourceLoc,
    scan: usize,
) -> Result<(), (Box<Diagnostic>, usize)> {
    if tokens.len() > 5 {
        return Err(event_header_width_error(loc, scan));
    }
    Ok(())
}

fn parse_event_authority(
    authority: Option<&str>,
    loc: &SourceLoc,
    scan: usize,
) -> Result<EventAuthority, (Box<Diagnostic>, usize)> {
    match authority {
        None | Some("proposed") => Ok(EventAuthority::Proposed),
        Some("accepted") => Ok(EventAuthority::Accepted),
        Some(other) => Err(event_authority_error(other, loc, scan)),
    }
}

fn parse_event_actions(
    body_raw: &str,
    loc: &SourceLoc,
    scan: usize,
) -> Result<Vec<EventAction>, (Box<Diagnostic>, usize)> {
    let mut actions = Vec::with_capacity(body_raw.split(';').count());
    for segment in body_raw.split(';') {
        let trimmed = segment.trim();
        if trimmed.is_empty() {
            continue;
        }
        actions.push(parse_event_action(trimmed, loc, scan)?);
    }
    if actions.is_empty() {
        return Err(empty_event_error(loc, scan));
    }
    Ok(actions)
}

fn parse_event_action(
    text: &str,
    loc: &SourceLoc,
    scan: usize,
) -> Result<EventAction, (Box<Diagnostic>, usize)> {
    let tokens = tokenize(text, loc).map_err(|diagnostic| (diagnostic, scan))?;
    if tokens.len() != 4 {
        return Err(invalid_event_action_arity(loc, scan));
    }
    let kind = parse_event_action_kind(tokens[0].as_str(), loc, scan)?;
    Ok(EventAction {
        kind,
        subject: tokens[1].text.clone(),
        predicate: tokens[2].text.clone(),
        value: token_to_value(&tokens[3]),
        loc: loc.clone(),
    })
}

fn parse_event_action_kind(
    action: &str,
    loc: &SourceLoc,
    scan: usize,
) -> Result<mneme_memory::FluentTransitionKind, (Box<Diagnostic>, usize)> {
    match action {
        "sets" => Ok(mneme_memory::FluentTransitionKind::Initiates),
        "terminates" => Ok(mneme_memory::FluentTransitionKind::Terminates),
        other => Err(unknown_event_action(other, loc, scan)),
    }
}

fn invalid_event_block(loc: &SourceLoc, scan: usize) -> (Box<Diagnostic>, usize) {
    (
        Diagnostic::boxed_syntax(
            loc,
            "invalid-event",
            "expected `event <id> at <timestamp> { ... }`",
        ),
        scan,
    )
}

fn unclosed_event_block(loc: &SourceLoc, scan: usize) -> (Box<Diagnostic>, usize) {
    (
        Diagnostic::boxed_syntax(loc, "unclosed-event", "unclosed `event { ... }` block"),
        scan,
    )
}

fn unclosed_event_close(loc: &SourceLoc, scan: usize) -> (Box<Diagnostic>, usize) {
    (
        Diagnostic::boxed_syntax(loc, "unclosed-event", "missing `}` in `event` block"),
        scan,
    )
}

fn event_tail_error(loc: &SourceLoc, scan: usize) -> (Box<Diagnostic>, usize) {
    (
        Diagnostic::boxed_syntax(
            loc,
            "invalid-event",
            "unexpected tokens after `}` in `event` block",
        ),
        scan,
    )
}

fn event_header_error(loc: &SourceLoc, scan: usize) -> (Box<Diagnostic>, usize) {
    (
        Diagnostic::boxed_syntax(
            loc,
            "invalid-event",
            "expected `event <id> at <timestamp> [proposed|accepted] { ... }`",
        ),
        scan,
    )
}

fn event_header_width_error(loc: &SourceLoc, scan: usize) -> (Box<Diagnostic>, usize) {
    (
        Diagnostic::boxed_syntax(
            loc,
            "invalid-event",
            "unexpected trailing event header tokens",
        ),
        scan,
    )
}

fn event_authority_error(
    authority: &str,
    loc: &SourceLoc,
    scan: usize,
) -> (Box<Diagnostic>, usize) {
    (
        Diagnostic::boxed_syntax(
            loc,
            "invalid-event",
            format!("unknown event authority `{authority}` (expected `proposed` or `accepted`)"),
        ),
        scan,
    )
}

fn empty_event_error(loc: &SourceLoc, scan: usize) -> (Box<Diagnostic>, usize) {
    (
        Diagnostic::boxed_syntax(
            loc,
            "empty-event",
            "event block must contain at least one `sets` or `terminates` action",
        ),
        scan,
    )
}

fn invalid_event_action_arity(loc: &SourceLoc, scan: usize) -> (Box<Diagnostic>, usize) {
    (
        Diagnostic::boxed_syntax(
            loc,
            "invalid-event-action",
            "expected `sets <subject> <predicate> <object>` or `terminates <subject> <predicate> <object>`",
        ),
        scan,
    )
}

fn unknown_event_action(action: &str, loc: &SourceLoc, scan: usize) -> (Box<Diagnostic>, usize) {
    (
        Diagnostic::boxed_syntax(
            loc,
            "invalid-event-action",
            format!("unknown event action `{action}` (expected `sets` or `terminates`)"),
        ),
        scan,
    )
}

fn parse_valid_range(
    text: &str,
    loc: &SourceLoc,
) -> Result<mneme_core::ValidTime, Box<Diagnostic>> {
    let Some((start_raw, end_raw)) = text.split_once("..") else {
        let instant = parse_timestamp(text, loc)?;
        return Ok(mneme_core::ValidTime::Bounded {
            start: Some(instant),
            end: None,
        });
    };
    let start = parse_optional_timestamp(start_raw, loc)?;
    let end = parse_optional_timestamp(end_raw, loc)?;
    ensure_valid_range_order(start, end, loc)?;
    Ok(mneme_core::ValidTime::Bounded { start, end })
}

fn parse_optional_timestamp(
    text: &str,
    loc: &SourceLoc,
) -> Result<Option<mneme_core::Timestamp>, Box<Diagnostic>> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        Ok(None)
    } else {
        parse_timestamp(trimmed, loc).map(Some)
    }
}

fn ensure_valid_range_order(
    start: Option<mneme_core::Timestamp>,
    end: Option<mneme_core::Timestamp>,
    loc: &SourceLoc,
) -> Result<(), Box<Diagnostic>> {
    if let (Some(lo), Some(hi)) = (start, end)
        && lo.nanos() >= hi.nanos()
    {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-valid-time",
            "half-open `valid <start>..<end>` requires `start < end`",
        ));
    }
    Ok(())
}

fn parse_timestamp(text: &str, loc: &SourceLoc) -> Result<mneme_core::Timestamp, Box<Diagnostic>> {
    if let Ok(ts) = mneme_core::Timestamp::parse(text) {
        return Ok(ts);
    }
    if let Ok(nanos) = text.parse::<i64>() {
        return Ok(mneme_core::Timestamp::from_nanos(nanos));
    }
    Err(Diagnostic::boxed_syntax(
        loc,
        "invalid-timestamp",
        format!("invalid timestamp `{text}` (expected RFC 3339 UTC or integer nanoseconds)"),
    ))
}

#[derive(Clone, Debug)]
struct Token {
    text: String,
    is_quoted: bool,
}

impl Token {
    fn as_str(&self) -> &str {
        &self.text
    }
}

fn token_to_value(token: &Token) -> mneme_core::Value {
    if token.is_quoted {
        return mneme_core::Value::string(token.text.clone());
    }
    if token.text == "true" {
        return mneme_core::Value::Boolean(true);
    }
    if token.text == "false" {
        return mneme_core::Value::Boolean(false);
    }
    if let Ok(num) = token.text.parse::<i64>() {
        return mneme_core::Value::integer(num);
    }
    mneme_core::Value::string(token.text.clone())
}

fn tokenize(input: &str, loc: &SourceLoc) -> Result<Vec<Token>, Box<Diagnostic>> {
    let mut tokens = Vec::with_capacity(input.chars().count());
    let mut chars = input.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        if ch == '"' {
            tokens.push(parse_quoted_token(&mut chars, loc)?);
            continue;
        }
        tokens.push(parse_bare_token(&mut chars));
    }
    Ok(tokens)
}

fn parse_quoted_token(
    chars: &mut impl Iterator<Item = char>,
    loc: &SourceLoc,
) -> Result<Token, Box<Diagnostic>> {
    chars.next();
    let (text, is_closed) = parse_quoted_body(chars);
    if !is_closed {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "unterminated-string",
            "unterminated quoted string literal",
        ));
    }
    Ok(Token {
        text,
        is_quoted: true,
    })
}

fn parse_quoted_body(chars: &mut impl Iterator<Item = char>) -> (String, bool) {
    let mut buf = String::new();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            let Some(escaped) = chars.next() else {
                break;
            };
            buf.push(unescape_char(escaped));
        } else if ch == '"' {
            return (buf, true);
        } else {
            buf.push(ch);
        }
    }
    (buf, false)
}

const fn unescape_char(escaped: char) -> char {
    match escaped {
        'n' => '\n',
        't' => '\t',
        'r' => '\r',
        other => other,
    }
}

fn parse_bare_token(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Token {
    let mut buf = String::new();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            break;
        }
        buf.push(ch);
        chars.next();
    }
    Token {
        text: buf,
        is_quoted: false,
    }
}

fn parse_rule_statement(text: &str, loc: &SourceLoc) -> Result<Statement, Box<Diagnostic>> {
    let trimmed = text.trim().strip_suffix('.').unwrap_or(text.trim()).trim();
    let Some((head_raw, body_raw)) = trimmed.split_once(":-") else {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-rule",
            "expected `rule <head> :- <body>.`",
        ));
    };
    let body = parse_rule_body(body_raw, loc)?;
    let rule_id = format!("dsl-rule-line-{}", loc.line);
    let rule = parse_rule_head_and_actions(rule_id, head_raw.trim(), body, loc)?;
    Ok(Statement::Rule {
        raw: text.to_owned(),
        rule,
        loc: loc.clone(),
    })
}

fn parse_rule_body(
    body_raw: &str,
    loc: &SourceLoc,
) -> Result<Vec<mneme_datalog::Literal>, Box<Diagnostic>> {
    let body_parts = split_top_level(body_raw, loc)?;
    if body_parts.is_empty() {
        return Err(invalid_rule_body(loc));
    }
    let body = parse_rule_literals(body_parts, loc)?;
    if body.is_empty() {
        return Err(invalid_rule_body(loc));
    }
    Ok(body)
}

fn invalid_rule_body(loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(
        loc,
        "invalid-rule",
        "rule body must contain at least one literal",
    )
}

fn parse_rule_literals(
    body_parts: Vec<&str>,
    loc: &SourceLoc,
) -> Result<Vec<mneme_datalog::Literal>, Box<Diagnostic>> {
    let mut body = Vec::with_capacity(body_parts.len());
    for part in body_parts {
        let piece = part.trim();
        if piece.is_empty() {
            continue;
        }
        body.push(parse_datalog_literal(piece, loc)?);
    }
    Ok(body)
}

fn parse_rule_head_and_actions(
    rule_id: String,
    head_raw: &str,
    body: Vec<mneme_datalog::Literal>,
    loc: &SourceLoc,
) -> Result<mneme_datalog::Rule, Box<Diagnostic>> {
    if let Some((head_part, with_part)) = split_top_level_keyword(head_raw) {
        let (head, lattice_merge) = parse_head_with_optional_merge(head_part.trim(), loc)?;
        let actions = parse_action_list(with_part.trim(), loc)?;
        let rule = mneme_datalog::Rule::new(rule_id, head, body).with_actions(actions);
        return Ok(attach_lattice_merge(rule, lattice_merge));
    }
    if head_raw.starts_with("union(") && head_raw.ends_with(')') {
        return parse_union_head_rule(rule_id, head_raw, body, loc);
    }
    if head_raw.starts_with("make(") && head_raw.ends_with(')') {
        return parse_make_head_rule(rule_id, head_raw, body, loc);
    }
    let (head, lattice_merge) = parse_head_with_optional_merge(head_raw, loc)?;
    Ok(attach_lattice_merge(
        mneme_datalog::Rule::new(rule_id, head, body),
        lattice_merge,
    ))
}

fn attach_lattice_merge(
    mut rule: mneme_datalog::Rule,
    lattice_merge: Option<mneme_datalog::LatticeMerge>,
) -> mneme_datalog::Rule {
    if let Some(merge) = lattice_merge {
        rule = rule.with_lattice_merge(merge);
    }
    rule
}

const LATTICE_WITH_SEPARATOR: &str = " with ";

fn split_top_level_keyword(input: &str) -> Option<(&str, &str)> {
    let split_at = find_top_level_keyword(input)?;
    Some((
        &input[..split_at],
        &input[split_at.saturating_add(LATTICE_WITH_SEPARATOR.len())..],
    ))
}

fn find_top_level_keyword(input: &str) -> Option<usize> {
    let bytes = input.as_bytes();
    let needle_bytes = LATTICE_WITH_SEPARATOR.as_bytes();
    let mut depth: u32 = 0;
    let mut is_in_quote = false;
    let mut is_escaped = false;
    let mut idx = 0_usize;
    while idx < bytes.len() {
        debug_assert!(idx < bytes.len());
        debug_assert!(is_in_quote || !is_escaped);
        let ch = bytes[idx];
        if is_in_quote {
            if is_escaped {
                is_escaped = false;
            } else if ch == b'\\' {
                is_escaped = true;
            } else if ch == b'"' {
                is_in_quote = false;
            }
            idx = idx.saturating_add(1);
            continue;
        }
        if ch == b'"' {
            is_in_quote = true;
        } else if ch == b'(' {
            depth = depth.saturating_add(1);
        } else if ch == b')' {
            depth = depth.saturating_sub(1);
        } else if depth == 0
            && idx.saturating_add(needle_bytes.len()) <= bytes.len()
            && &bytes[idx..idx.saturating_add(needle_bytes.len())] == needle_bytes
        {
            return Some(idx);
        }
        idx = idx.saturating_add(1);
    }
    None
}

fn parse_action_list(
    raw: &str,
    loc: &SourceLoc,
) -> Result<Vec<mneme_datalog::Action>, Box<Diagnostic>> {
    let parts = split_top_level(raw, loc)?;
    if parts.is_empty() {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-egraph-action",
            "expected at least one `union(...)` or `make(...)` action after `with`",
        ));
    }
    let mut actions = Vec::with_capacity(parts.len());
    for part in parts {
        let piece = part.trim();
        if piece.is_empty() {
            continue;
        }
        actions.push(parse_single_action(piece, loc)?);
    }
    Ok(actions)
}

fn parse_single_action(
    text: &str,
    loc: &SourceLoc,
) -> Result<mneme_datalog::Action, Box<Diagnostic>> {
    if let Some(inner) = text
        .strip_prefix("union(")
        .and_then(|s| s.strip_suffix(')'))
    {
        return parse_union_action(inner, loc);
    }
    if let Some(inner) = text.strip_prefix("make(").and_then(|s| s.strip_suffix(')')) {
        let (constructor, ctor_args, bind) = parse_make_inner(inner, loc)?;
        return Ok(mneme_datalog::Action::Make {
            constructor,
            args: ctor_args,
            bind,
        });
    }
    Err(unsupported_egraph_action(text, loc))
}

fn unsupported_egraph_action(text: &str, loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(
        loc,
        "invalid-egraph-action",
        format!("unsupported e-graph action `{text}` (expected `union(...)` or `make(...)`)"),
    )
}

fn parse_union_action(
    inner: &str,
    loc: &SourceLoc,
) -> Result<mneme_datalog::Action, Box<Diagnostic>> {
    let args = split_top_level(inner, loc)?;
    if args.len() != 2 {
        return Err(invalid_union_arity(loc));
    }
    let left = parse_term_expr(args[0].trim(), 0, loc)?;
    let right = parse_term_expr(args[1].trim(), 0, loc)?;
    match (left, right) {
        (mneme_datalog::TermExpr::Leaf(l), mneme_datalog::TermExpr::Leaf(r)) => {
            Ok(mneme_datalog::Action::Union { left: l, right: r })
        }
        (l, r) => Ok(mneme_datalog::Action::UnionExpr { left: l, right: r }),
    }
}

fn invalid_union_arity(loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(
        loc,
        "invalid-union-action",
        "expected `union(<lhs>, <rhs>)` with exactly 2 arguments",
    )
}

fn parse_union_head_rule(
    rule_id: String,
    head_raw: &str,
    body: Vec<mneme_datalog::Literal>,
    loc: &SourceLoc,
) -> Result<mneme_datalog::Rule, Box<Diagnostic>> {
    let action = parse_single_action(head_raw, loc)?;
    match action {
        mneme_datalog::Action::Union { left, right } => {
            Ok(mneme_datalog::Rule::union(rule_id, left, right, body))
        }
        mneme_datalog::Action::UnionExpr { left, right } => {
            Ok(mneme_datalog::Rule::union_expr(rule_id, left, right, body))
        }
        mneme_datalog::Action::Make { .. } | mneme_datalog::Action::MergeEntity { .. } => {
            Err(Diagnostic::boxed_syntax(
                loc,
                "invalid-union-head",
                "expected `union(<lhs>, <rhs>)` head",
            ))
        }
    }
}

fn parse_make_head_rule(
    rule_id: String,
    head_raw: &str,
    body: Vec<mneme_datalog::Literal>,
    loc: &SourceLoc,
) -> Result<mneme_datalog::Rule, Box<Diagnostic>> {
    let inner = make_head_inner(head_raw, loc)?;
    let (constructor, ctor_args, bind) = parse_make_inner(inner, loc)?;
    let bind_var = bind.unwrap_or_else(|| "__egraph_made".to_owned());
    let head = egraph_node_head((constructor.as_str(), bind_var.as_str()));
    Ok(mneme_datalog::Rule::make(
        rule_id,
        head,
        constructor,
        ctor_args,
        Some(bind_var),
        body,
    ))
}

fn make_head_inner<'a>(head_raw: &'a str, loc: &SourceLoc) -> Result<&'a str, Box<Diagnostic>> {
    head_raw
        .strip_prefix("make(")
        .and_then(|s| s.strip_suffix(')'))
        .ok_or_else(|| {
            Diagnostic::boxed_syntax(loc, "invalid-make-head", "expected `make(ctor(...), Var)`")
        })
}

fn egraph_node_head(names: (&str, &str)) -> mneme_datalog::Atom {
    let (constructor, bind_var) = names;
    mneme_datalog::Atom::new(
        "egraph_node",
        vec![
            mneme_datalog::Term::constant(mneme_core::Value::symbol(constructor)),
            mneme_datalog::Term::var(bind_var),
        ],
    )
}

fn parse_make_inner(
    inner: &str,
    loc: &SourceLoc,
) -> Result<(String, Vec<mneme_datalog::TermExpr>, Option<String>), Box<Diagnostic>> {
    let parts = split_top_level(inner, loc)?;
    if parts.is_empty() || parts.len() > 2 {
        return Err(invalid_make_arity(loc));
    }
    let expr = parse_term_expr(parts[0].trim(), 0, loc)?;
    let mneme_datalog::TermExpr::Apply { constructor, args } = expr else {
        return Err(non_application_make(loc));
    };
    let bind = parse_make_bind(&parts, loc)?;
    Ok((constructor, args, bind))
}

fn invalid_make_arity(loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(
        loc,
        "invalid-make-action",
        "expected `make(ctor(arg1, ...))` or `make(ctor(arg1, ...), BindVar)`",
    )
}

fn non_application_make(loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(
        loc,
        "invalid-make-action",
        "first argument to `make(...)` must be a constructor application `ctor(arg1, ...)`",
    )
}

fn parse_make_bind(parts: &[&str], loc: &SourceLoc) -> Result<Option<String>, Box<Diagnostic>> {
    if parts.len() != 2 {
        return Ok(None);
    }
    let var_name = parts[1].trim();
    let first = var_name.chars().next().unwrap_or('a');
    if !first.is_ascii_uppercase() && first != '_' {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-make-bind",
            format!("`make` bind target `{var_name}` must be a variable name"),
        ));
    }
    Ok(Some(var_name.to_owned()))
}

struct HeadArgument {
    term: mneme_datalog::Term,
    merge: Option<mneme_datalog::LatticeMerge>,
}

fn parse_head_with_optional_merge(
    text: &str,
    loc: &SourceLoc,
) -> Result<(mneme_datalog::Atom, Option<mneme_datalog::LatticeMerge>), Box<Diagnostic>> {
    let (predicate, inner) = split_atom_parts(text, loc)?;
    let arg_parts = split_top_level(inner, loc)?;
    let mut terms = Vec::with_capacity(arg_parts.len());
    let mut lattice_merge: Option<mneme_datalog::LatticeMerge> = None;
    for arg in arg_parts {
        let trimmed = arg.trim();
        if trimmed.is_empty() {
            continue;
        }
        let argument = parse_head_argument(trimmed, terms.len(), lattice_merge.is_some(), loc)?;
        if let Some(merge) = argument.merge {
            lattice_merge = Some(merge);
        }
        terms.push(argument.term);
    }
    Ok((mneme_datalog::Atom::new(predicate, terms), lattice_merge))
}

fn split_atom_parts<'a>(
    text: &'a str,
    loc: &SourceLoc,
) -> Result<(&'a str, &'a str), Box<Diagnostic>> {
    let Some((pred_raw, rest)) = text.split_once('(') else {
        return Err(missing_atom_application(text, loc));
    };
    let Some(inner) = rest.strip_suffix(')') else {
        return Err(missing_atom_close(text, loc));
    };
    let predicate = pred_raw.trim();
    if predicate.is_empty() {
        return Err(empty_atom_predicate(loc));
    }
    Ok((predicate, inner))
}

fn missing_atom_application(text: &str, loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(
        loc,
        "invalid-rule-atom",
        format!("expected `predicate(arg1, ...)` in rule, got `{text}`"),
    )
}

fn missing_atom_close(text: &str, loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(
        loc,
        "invalid-rule-atom",
        format!("missing closing `)` in atom `{text}`"),
    )
}

fn empty_atom_predicate(loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(
        loc,
        "invalid-rule-atom",
        "atom predicate name must not be empty",
    )
}

fn parse_head_argument(
    text: &str,
    column_index: usize,
    has_merge: bool,
    loc: &SourceLoc,
) -> Result<HeadArgument, Box<Diagnostic>> {
    let Some(merge_inner) = merge_argument_inner(text) else {
        return Ok(HeadArgument {
            term: parse_datalog_term(text, loc)?,
            merge: None,
        });
    };
    if has_merge {
        return Err(duplicate_lattice_merge(loc));
    }
    let (column, op, term) = parse_lattice_merge(merge_inner, column_index, loc)?;
    Ok(HeadArgument {
        term,
        merge: Some(mneme_datalog::LatticeMerge { column, op }),
    })
}

fn merge_argument_inner(text: &str) -> Option<&str> {
    text.strip_prefix("merge(")?.strip_suffix(')')
}

fn duplicate_lattice_merge(loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(
        loc,
        "duplicate-lattice-merge",
        "at most one `merge(...)` lattice column is permitted per rule head",
    )
}

fn parse_lattice_merge(
    inner: &str,
    column_index: usize,
    loc: &SourceLoc,
) -> Result<(u32, mneme_datalog::LatticeOp, mneme_datalog::Term), Box<Diagnostic>> {
    let parts = split_top_level(inner, loc)?;
    if parts.len() != 2 {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-lattice-merge",
            "expected `merge(max|min|set-union, <term>)`",
        ));
    }
    let op = parse_lattice_op(parts[0].trim(), loc)?;
    let column = lattice_column(column_index, loc)?;
    let term = parse_datalog_term(parts[1].trim(), loc)?;
    Ok((column, op, term))
}

fn parse_lattice_op(
    raw: &str,
    loc: &SourceLoc,
) -> Result<mneme_datalog::LatticeOp, Box<Diagnostic>> {
    match raw {
        "max" => Ok(mneme_datalog::LatticeOp::Max),
        "min" => Ok(mneme_datalog::LatticeOp::Min),
        "set-union" | "set_union" => Ok(mneme_datalog::LatticeOp::SetUnion),
        other => Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-lattice-op",
            format!("unknown lattice merge op `{other}` (expected `max`, `min`, or `set-union`)"),
        )),
    }
}

fn lattice_column(column_index: usize, loc: &SourceLoc) -> Result<u32, Box<Diagnostic>> {
    u32::try_from(column_index).map_err(|_| {
        Diagnostic::boxed_syntax(
            loc,
            "invalid-lattice-merge",
            "lattice column index exceeds u32",
        )
    })
}

struct ExtractOptions {
    stratum: mneme_datalog::EpistemicStatus,
    weight_specs: Vec<(String, u64)>,
}

impl ExtractOptions {
    fn new() -> Self {
        Self {
            stratum: mneme_datalog::EpistemicStatus::Proposed,
            weight_specs: Vec::new(),
        }
    }

    fn apply_token(
        &mut self,
        tokens: &[Token],
        idx: usize,
        loc: &SourceLoc,
    ) -> Result<usize, Box<Diagnostic>> {
        match tokens[idx].as_str() {
            "stratum" => {
                self.stratum = parse_extract_stratum(tokens, idx, loc)?;
                Ok(idx.saturating_add(2))
            }
            "weight" => {
                self.weight_specs
                    .push(parse_extract_weight(tokens, idx, loc)?);
                Ok(idx.saturating_add(2))
            }
            other => Err(extract_option_error(other, loc)),
        }
    }
}

fn parse_extract_statement(text: &str, loc: &SourceLoc) -> Result<Statement, Box<Diagnostic>> {
    let trimmed = trim_extract_text(text);
    if trimmed.is_empty() {
        return Err(empty_extract_statement(loc));
    }
    let (expr_raw, rest_raw) = split_first_expr(trimmed, loc)?;
    let target = parse_term_expr(expr_raw.trim(), 0, loc)?;
    let options = parse_extract_options(rest_raw, loc)?;
    Ok(Statement::Extract {
        target,
        stratum: options.stratum,
        weights: options.weight_specs.into_iter().collect(),
        loc: loc.clone(),
    })
}

fn trim_extract_text(text: &str) -> &str {
    text.trim().strip_suffix('.').unwrap_or(text.trim()).trim()
}

fn empty_extract_statement(loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(
        loc,
        "invalid-extract",
        "expected `extract <expr> [stratum accepted|proposed] [weight <ctor>=<cost> ...]`",
    )
}

fn parse_extract_options(
    rest_raw: &str,
    loc: &SourceLoc,
) -> Result<ExtractOptions, Box<Diagnostic>> {
    let rest_tokens = tokenize(rest_raw, loc)?;
    let mut options = ExtractOptions::new();
    let mut idx = 0_usize;
    while idx < rest_tokens.len() {
        idx = options.apply_token(&rest_tokens, idx, loc)?;
    }
    Ok(options)
}

fn extract_option_error(token: &str, loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(
        loc,
        "invalid-extract",
        format!("unexpected token `{token}` in `extract` statement"),
    )
}

fn parse_extract_stratum(
    tokens: &[Token],
    idx: usize,
    loc: &SourceLoc,
) -> Result<mneme_datalog::EpistemicStatus, Box<Diagnostic>> {
    let Some(value) = tokens.get(idx.saturating_add(1)) else {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-extract",
            "missing stratum value after `stratum` (expected `accepted` or `proposed`)",
        ));
    };
    parse_extract_stratum_value(value.as_str(), loc)
}

fn parse_extract_stratum_value(
    value: &str,
    loc: &SourceLoc,
) -> Result<mneme_datalog::EpistemicStatus, Box<Diagnostic>> {
    match value {
        "accepted" | "certain" => Ok(mneme_datalog::EpistemicStatus::Accepted),
        "proposed" | "shadow" => Ok(mneme_datalog::EpistemicStatus::Proposed),
        other => Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-extract-stratum",
            format!("invalid extract stratum `{other}` (expected `accepted` or `proposed`)"),
        )),
    }
}

fn parse_extract_weight(
    tokens: &[Token],
    idx: usize,
    loc: &SourceLoc,
) -> Result<(String, u64), Box<Diagnostic>> {
    let spec = extract_weight_spec(tokens, idx, loc)?;
    let (constructor, cost_text) = split_weight_spec(spec.as_str(), loc)?;
    let constructor = constructor.trim();
    let cost = cost_text.trim().parse::<u64>().map_err(|_| {
        Diagnostic::boxed_syntax(
            loc,
            "invalid-extract-weight",
            format!("invalid integer cost `{cost_text}` for constructor `{constructor}`"),
        )
    })?;
    ensure_weight_constructor(constructor, loc)?;
    Ok((constructor.to_owned(), cost))
}

fn extract_weight_spec<'a>(
    tokens: &'a [Token],
    idx: usize,
    loc: &SourceLoc,
) -> Result<&'a Token, Box<Diagnostic>> {
    tokens.get(idx.saturating_add(1)).ok_or_else(|| {
        Diagnostic::boxed_syntax(
            loc,
            "invalid-extract-weight",
            "missing `<ctor>=<u64>` after `weight`",
        )
    })
}

fn split_weight_spec<'a>(
    spec: &'a str,
    loc: &SourceLoc,
) -> Result<(&'a str, &'a str), Box<Diagnostic>> {
    let Some((constructor, cost_text)) = spec.split_once('=') else {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-extract-weight",
            format!("expected `<ctor>=<u64>` weight, got `{spec}`"),
        ));
    };
    Ok((constructor, cost_text))
}

fn ensure_weight_constructor(constructor: &str, loc: &SourceLoc) -> Result<(), Box<Diagnostic>> {
    if constructor.is_empty() {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-extract-weight",
            "constructor name in `weight` must not be empty",
        ));
    }
    Ok(())
}

fn split_first_expr<'a>(
    input: &'a str,
    loc: &SourceLoc,
) -> Result<(&'a str, &'a str), Box<Diagnostic>> {
    let end = find_extract_expr_end(input, loc)?;
    Ok((&input[..end], input[end..].trim()))
}

fn find_extract_expr_end(input: &str, loc: &SourceLoc) -> Result<usize, Box<Diagnostic>> {
    let bytes = input.as_bytes();
    let mut depth: u32 = 0;
    let mut is_in_quote = false;
    let mut is_escaped = false;
    let mut idx = 0_usize;
    while idx < bytes.len() {
        debug_assert!(idx < bytes.len());
        debug_assert!(is_in_quote || !is_escaped);
        let ch = bytes[idx];
        if is_in_quote {
            if is_escaped {
                is_escaped = false;
            } else if ch == b'\\' {
                is_escaped = true;
            } else if ch == b'"' {
                is_in_quote = false;
            }
            idx = idx.saturating_add(1);
            continue;
        }
        if ch == b'"' {
            is_in_quote = true;
        } else if ch == b'(' {
            depth = depth.saturating_add(1);
        } else if ch == b')' {
            if depth == 0 {
                return Err(Diagnostic::boxed_syntax(
                    loc,
                    "unbalanced-paren",
                    "unmatched `)` in `extract` target",
                ));
            }
            depth = depth.saturating_sub(1);
        } else if ch.is_ascii_whitespace() && depth == 0 {
            return Ok(idx);
        }
        idx = idx.saturating_add(1);
    }
    if is_in_quote || depth != 0 {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "unbalanced-expr",
            "unclosed string or parenthesis in `extract` target",
        ));
    }
    Ok(input.len())
}

struct TermFrame<'a> {
    constructor: &'a str,
    args: Vec<mneme_datalog::TermExpr>,
    parts: std::vec::IntoIter<&'a str>,
    depth: u32,
}

impl<'a> TermFrame<'a> {
    fn next_part(&mut self) -> Option<&'a str> {
        self.parts
            .by_ref()
            .map(str::trim)
            .find(|part| !part.is_empty())
    }

    fn finish(self) -> mneme_datalog::TermExpr {
        mneme_datalog::TermExpr::apply(self.constructor, self.args)
    }
}

struct ConstructorWalk<'a> {
    loc: &'a SourceLoc,
    frames: Vec<TermFrame<'a>>,
    current: &'a str,
    depth: u32,
}

impl<'a> ConstructorWalk<'a> {
    fn new(text: &'a str, depth: u32, loc: &'a SourceLoc) -> Self {
        Self {
            loc,
            frames: Vec::new(),
            current: text.trim(),
            depth,
        }
    }

    fn parse(mut self) -> Result<mneme_datalog::TermExpr, Box<Diagnostic>> {
        loop {
            if let Some(expr) = self.step()? {
                return Ok(expr);
            }
        }
    }

    fn step(&mut self) -> Result<Option<mneme_datalog::TermExpr>, Box<Diagnostic>> {
        self.ensure_parseable()?;
        let Some(mut frame) = open_term_frame(self.current, self.depth, self.loc)? else {
            return self.finish_leaf();
        };
        match frame.next_part() {
            Some(part) => {
                self.frames.push(frame);
                self.descend(part);
                Ok(None)
            }
            None => Ok(self.attach(frame.finish())),
        }
    }

    fn ensure_parseable(&self) -> Result<(), Box<Diagnostic>> {
        if self.depth > mneme_datalog::MAX_TERM_EXPR_DEPTH {
            return Err(term_expr_depth_error(self.loc));
        }
        if self.current.is_empty() {
            return Err(empty_term_expr_error(self.loc));
        }
        Ok(())
    }

    fn finish_leaf(&mut self) -> Result<Option<mneme_datalog::TermExpr>, Box<Diagnostic>> {
        let leaf = mneme_datalog::TermExpr::Leaf(parse_datalog_term(self.current, self.loc)?);
        Ok(self.attach(leaf))
    }

    fn attach(&mut self, mut expr: mneme_datalog::TermExpr) -> Option<mneme_datalog::TermExpr> {
        loop {
            let Some(mut parent) = self.frames.pop() else {
                return Some(expr);
            };
            parent.args.push(expr);
            if let Some(part) = parent.next_part() {
                self.depth = parent.depth;
                self.frames.push(parent);
                self.descend(part);
                return None;
            }
            expr = parent.finish();
        }
    }

    fn descend(&mut self, part: &'a str) {
        self.current = part;
        self.depth = self.depth.saturating_add(1);
    }
}

pub fn parse_term_expr(
    text: &str,
    depth: u32,
    loc: &SourceLoc,
) -> Result<mneme_datalog::TermExpr, Box<Diagnostic>> {
    ConstructorWalk::new(text, depth, loc).parse()
}

fn open_term_frame<'a>(
    text: &'a str,
    depth: u32,
    loc: &SourceLoc,
) -> Result<Option<TermFrame<'a>>, Box<Diagnostic>> {
    let Some((constructor_raw, inner)) = split_term_application(text, loc)? else {
        return Ok(None);
    };
    let constructor = trim_term_constructor(constructor_raw, loc)?;
    let parts = split_top_level(inner, loc)?;
    Ok(Some(TermFrame {
        constructor,
        args: Vec::with_capacity(parts.len()),
        parts: parts.into_iter(),
        depth,
    }))
}

fn split_term_application<'a>(
    text: &'a str,
    loc: &SourceLoc,
) -> Result<Option<(&'a str, &'a str)>, Box<Diagnostic>> {
    if text.starts_with('"') {
        return Ok(None);
    }
    let Some((constructor_raw, rest)) = text.split_once('(') else {
        return Ok(None);
    };
    let Some(inner) = rest.strip_suffix(')') else {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-term-expr",
            format!("missing closing `)` in constructor expression `{text}`"),
        ));
    };
    Ok(Some((constructor_raw, inner)))
}

fn trim_term_constructor<'a>(
    constructor_raw: &'a str,
    loc: &SourceLoc,
) -> Result<&'a str, Box<Diagnostic>> {
    let constructor = constructor_raw.trim();
    if constructor.is_empty() {
        return Err(Diagnostic::boxed_syntax(
            loc,
            "invalid-term-expr",
            "constructor name must not be empty",
        ));
    }
    Ok(constructor)
}

fn term_expr_depth_error(loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(
        loc,
        "term-expr-depth",
        format!(
            "nested constructor expression exceeds maximum depth {}",
            mneme_datalog::MAX_TERM_EXPR_DEPTH
        ),
    )
}

fn empty_term_expr_error(loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(loc, "invalid-rule-term", "empty term expression")
}

/// Return the first unbound variable in a parsed extraction target.
pub fn extract_target_variable(expr: &mneme_datalog::TermExpr) -> Option<&str> {
    match expr {
        mneme_datalog::TermExpr::Leaf(mneme_datalog::Term::Variable(name)) => Some(name),
        mneme_datalog::TermExpr::Leaf(mneme_datalog::Term::Constant(_)) => None,
        mneme_datalog::TermExpr::Apply { args, .. } => {
            args.iter().find_map(extract_target_variable)
        }
    }
}

fn parse_datalog_literal(
    text: &str,
    loc: &SourceLoc,
) -> Result<mneme_datalog::Literal, Box<Diagnostic>> {
    if let Some(rest) = text.strip_prefix("not ").or_else(|| text.strip_prefix('!')) {
        let atom = parse_datalog_atom(rest.trim(), loc)?;
        return Ok(mneme_datalog::Literal::Negative(atom));
    }
    if let Some(cmp) = try_parse_compare(text, loc)? {
        return Ok(cmp);
    }
    Ok(mneme_datalog::Literal::Positive(parse_datalog_atom(
        text, loc,
    )?))
}

const COMPARE_OPS: [(&str, mneme_datalog::CompareOp); 6] = [
    ("!=", mneme_datalog::CompareOp::Ne),
    ("==", mneme_datalog::CompareOp::Eq),
    ("<=", mneme_datalog::CompareOp::Le),
    (">=", mneme_datalog::CompareOp::Ge),
    ("<", mneme_datalog::CompareOp::Lt),
    (">", mneme_datalog::CompareOp::Gt),
];

fn try_parse_compare(
    text: &str,
    loc: &SourceLoc,
) -> Result<Option<mneme_datalog::Literal>, Box<Diagnostic>> {
    if text.contains('(') {
        return Ok(None);
    }
    for (symbol, op) in COMPARE_OPS {
        if let Some((lhs, rhs)) = text.split_once(symbol) {
            let left = parse_datalog_term(lhs.trim(), loc)?;
            let right = parse_datalog_term(rhs.trim(), loc)?;
            return Ok(Some(mneme_datalog::Literal::Compare { op, left, right }));
        }
    }
    Ok(None)
}

fn parse_datalog_atom(text: &str, loc: &SourceLoc) -> Result<mneme_datalog::Atom, Box<Diagnostic>> {
    let (predicate, inner) = split_atom_parts(text, loc)?;
    let arg_parts = split_top_level(inner, loc)?;
    let terms = parse_atom_terms(arg_parts, loc)?;
    Ok(mneme_datalog::Atom::new(predicate, terms))
}

fn parse_atom_terms(
    arg_parts: Vec<&str>,
    loc: &SourceLoc,
) -> Result<Vec<mneme_datalog::Term>, Box<Diagnostic>> {
    let mut terms = Vec::with_capacity(arg_parts.len());
    for arg in arg_parts {
        let trimmed = arg.trim();
        if trimmed.is_empty() {
            continue;
        }
        terms.push(parse_datalog_term(trimmed, loc)?);
    }
    Ok(terms)
}

fn parse_datalog_term(text: &str, loc: &SourceLoc) -> Result<mneme_datalog::Term, Box<Diagnostic>> {
    if text.is_empty() {
        return Err(empty_datalog_term(loc));
    }
    if let Some(inner) = quoted_term_text(text) {
        return Ok(mneme_datalog::Term::constant(mneme_core::Value::string(
            inner.to_owned(),
        )));
    }
    if let Ok(num) = text.parse::<i64>() {
        return Ok(mneme_datalog::Term::constant(mneme_core::Value::integer(
            num,
        )));
    }
    Ok(classify_datalog_term(text))
}

fn empty_datalog_term(loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(loc, "invalid-rule-term", "empty term in rule atom")
}

fn quoted_term_text(text: &str) -> Option<&str> {
    text.strip_prefix('"')?.strip_suffix('"')
}

fn classify_datalog_term(text: &str) -> mneme_datalog::Term {
    let first = text.chars().next().unwrap_or('a');
    if first.is_ascii_uppercase() || first == '_' {
        return mneme_datalog::Term::var(text);
    }
    mneme_datalog::Term::constant(mneme_core::Value::symbol(text))
}

fn split_top_level<'a>(input: &'a str, loc: &SourceLoc) -> Result<Vec<&'a str>, Box<Diagnostic>> {
    let mut scan = RuleDelimiters::default();
    let mut chars = input.char_indices();
    let mut start = 0;
    std::iter::from_fn(|| scan.next_segment(&mut chars, &mut start, input, loc)).collect()
}

#[derive(Default)]
struct RuleDelimiters {
    depth: u32,
    is_quoted: bool,
    is_escaped: bool,
}

impl RuleDelimiters {
    fn next_segment<'a>(
        &mut self,
        chars: &mut std::str::CharIndices<'a>,
        start: &mut usize,
        input: &'a str,
        loc: &SourceLoc,
    ) -> Option<Result<&'a str, Box<Diagnostic>>> {
        let next = chars
            .by_ref()
            .find_map(|(offset_bytes, ch)| self.boundary_at(offset_bytes, ch, loc));
        match next {
            Some(Ok(end)) => {
                let begin = std::mem::replace(start, end.saturating_add(1));
                Some(Ok(&input[begin..end]))
            }
            Some(Err(error)) => Some(Err(error)),
            None => {
                let begin = std::mem::replace(start, input.len());
                self.finish(&input[begin..], loc).transpose()
            }
        }
    }

    fn boundary_at(
        &mut self,
        offset_bytes: usize,
        ch: char,
        loc: &SourceLoc,
    ) -> Option<Result<usize, Box<Diagnostic>>> {
        self.is_split(ch, loc)
            .map(|is_split| is_split.then_some(offset_bytes))
            .transpose()
    }

    fn is_split(&mut self, ch: char, loc: &SourceLoc) -> Result<bool, Box<Diagnostic>> {
        if self.consume_quote(ch) {
            return Ok(false);
        }
        match ch {
            '(' => self.depth = self.depth.saturating_add(1),
            ')' => {
                self.depth = self
                    .depth
                    .checked_sub(1)
                    .ok_or_else(|| unmatched_close(loc))?
            }
            ',' => return Ok(self.depth == 0),
            _ => return Ok(false),
        }
        Ok(false)
    }

    fn consume_quote(&mut self, ch: char) -> bool {
        if !self.is_quoted {
            self.is_quoted = ch == '"';
            return self.is_quoted;
        }
        if self.is_escaped {
            self.is_escaped = false;
        } else if ch == '\\' {
            self.is_escaped = true;
        } else if ch == '"' {
            self.is_quoted = false;
        }
        true
    }

    fn finish<'a>(
        &self,
        tail: &'a str,
        loc: &SourceLoc,
    ) -> Result<Option<&'a str>, Box<Diagnostic>> {
        if self.is_quoted || self.depth != 0 {
            return Err(Diagnostic::boxed_syntax(
                loc,
                "unbalanced-rule",
                "unclosed string or parenthesis in rule",
            ));
        }
        Ok((!tail.trim().is_empty()).then_some(tail))
    }
}

fn unmatched_close(loc: &SourceLoc) -> Box<Diagnostic> {
    Diagnostic::boxed_syntax(loc, "unbalanced-paren", "unmatched `)` in rule")
}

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
pub struct DslDiagnostic {
    pub file: String,
    pub line: u64,
    pub col: u64,
    pub code: String,
    pub message: String,
    pub conflicting_ids: Vec<String>,
    pub minimal_antichains: Vec<Vec<String>>,
}

impl DslDiagnostic {
    fn boxed_syntax(loc: &SourceLoc, code: &str, message: impl Into<String>) -> Box<Self> {
        Box::new(Self::syntax(loc, code, message))
    }

    pub fn syntax(loc: &SourceLoc, code: &str, message: impl Into<String>) -> Self {
        DslDiagnostic {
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

/// Extract (if AsciiDoc) and deterministically parse all DSL statements.
pub fn parse_source(
    file: &str,
    text: &str,
    format: SourceFormat,
) -> Result<Vec<Statement>, Vec<DslDiagnostic>> {
    match format {
        SourceFormat::Mneme => parse_block(file, text, 1),
        SourceFormat::AsciiDoc => {
            let blocks = mneme_doc::extract_dsl_sections(text).map_err(|diag| {
                vec![DslDiagnostic::syntax(
                    &SourceLoc {
                        file: file.to_owned(),
                        line: diag.line as u64,
                        col: diag.column as u64,
                    },
                    diag.code,
                    diag.message,
                )]
            })?;
            let mut statements = Vec::with_capacity(blocks.len());
            let mut errors = Vec::with_capacity(blocks.len());
            for block in blocks {
                match parse_block(file, &block.content, block.start_line) {
                    Ok(parsed) => statements.extend(parsed),
                    Err(diags) => errors.extend(diags),
                }
            }
            if errors.is_empty() {
                Ok(statements)
            } else {
                Err(errors)
            }
        }
    }
}

fn parse_block(
    file: &str,
    text: &str,
    base_line: u64,
) -> Result<Vec<Statement>, Vec<DslDiagnostic>> {
    let lines: Vec<&str> = text.lines().collect();
    let mut statements = Vec::with_capacity(lines.len());
    let mut errors = Vec::with_capacity(lines.len());
    let mut idx: usize = 0;

    while idx < lines.len() {
        let line_no = base_line.saturating_add(idx as u64);
        let raw = strip_line_comment(lines[idx]).trim();
        if raw.is_empty() {
            idx = idx.saturating_add(1);
            continue;
        }
        let loc = SourceLoc {
            file: file.to_owned(),
            line: line_no,
            col: 1,
        };
        if raw.starts_with("event ") || raw == "event" {
            match parse_event_statement(&lines, idx, base_line, file) {
                Ok((stmt, next_idx)) => {
                    statements.push(stmt);
                    idx = next_idx;
                }
                Err((diag, next_idx)) => {
                    errors.push(*diag);
                    idx = next_idx;
                }
            }
            continue;
        }
        match parse_single_line_statement(raw, &loc) {
            Ok(stmt) => statements.push(stmt),
            Err(diag) => errors.push(*diag),
        }
        idx = idx.saturating_add(1);
    }

    if errors.is_empty() {
        Ok(statements)
    } else {
        Err(errors)
    }
}

fn strip_line_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut is_in_quote = false;
    let mut is_escaped = false;
    let mut idx = 0_usize;
    while idx < bytes.len() {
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
            return &line[..idx];
        }
        if ch == b'/' && bytes.get(idx.saturating_add(1)) == Some(&b'/') {
            return &line[..idx];
        }
        idx = idx.saturating_add(1);
    }
    line
}

fn parse_single_line_statement(
    raw: &str,
    loc: &SourceLoc,
) -> Result<Statement, Box<DslDiagnostic>> {
    if let Some(rest) = raw.strip_prefix("rule ") {
        return parse_rule_statement(rest.trim(), loc);
    }
    if let Some(rest) = raw.strip_prefix("extract ") {
        return parse_extract_statement(rest.trim(), loc);
    }
    let tokens = tokenize(raw, loc)?;
    let Some(first) = tokens.first() else {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "empty-statement",
            "empty statement",
        ));
    };
    match first.as_str() {
        "scope" => parse_scope(&tokens, loc),
        "declare" => parse_declare(&tokens, loc),
        "propose" => parse_claim(ClaimVerb::Propose, &tokens, loc),
        "assert" => parse_claim(ClaimVerb::Assert, &tokens, loc),
        "ratify" => parse_ratify(&tokens, loc),
        "defeat" => parse_defeat(&tokens, loc),
        other => Err(DslDiagnostic::boxed_syntax(
            loc,
            "unknown-statement",
            format!("unknown DSL statement keyword `{other}`"),
        )),
    }
}

fn parse_scope(tokens: &[Token], loc: &SourceLoc) -> Result<Statement, Box<DslDiagnostic>> {
    if tokens.len() != 2 {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-scope",
            "expected `scope <class:local>`",
        ));
    }
    let scope_text = tokens[1].as_str().to_owned();
    if parse_scope_str(&scope_text).is_err() {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-scope",
            format!("invalid scope identifier `{scope_text}` (expected `class:local`)"),
        ));
    }
    Ok(Statement::Scope {
        scope: scope_text,
        loc: loc.clone(),
    })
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

fn parse_declare(tokens: &[Token], loc: &SourceLoc) -> Result<Statement, Box<DslDiagnostic>> {
    if tokens.len() != 3 {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-declaration",
            "expected `declare functional <predicate>` or `declare inertial <predicate>`",
        ));
    }
    let Some(kind) = mneme_memory::PredicateTrait::parse(tokens[1].as_str()) else {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-declaration",
            format!(
                "unknown predicate trait `{}` (expected `functional` or `inertial`)",
                tokens[1].as_str()
            ),
        ));
    };
    let predicate = tokens[2].as_str().trim().to_owned();
    if predicate.is_empty() {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-declaration",
            "declared predicate name must not be empty",
        ));
    }
    Ok(Statement::DeclareTrait {
        predicate,
        kind,
        loc: loc.clone(),
    })
}

fn parse_claim(
    verb: ClaimVerb,
    tokens: &[Token],
    loc: &SourceLoc,
) -> Result<Statement, Box<DslDiagnostic>> {
    let mut pos: usize = 1;
    let label = if let Some(tok) = tokens.get(pos)
        && !tok.is_quoted
        && let Some(lbl) = tok.text.strip_suffix(':')
    {
        pos = pos.saturating_add(1);
        if lbl.is_empty() {
            return Err(DslDiagnostic::boxed_syntax(
                loc,
                "invalid-label",
                "claim label must not be empty",
            ));
        }
        Some(lbl.to_owned())
    } else {
        None
    };

    let Some(subject_tok) = tokens.get(pos) else {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-claim",
            "expected `<verb> [label:] <subject> <predicate> <object> [valid <start>..<end>] [source <ref>]`",
        ));
    };
    let Some(pred_tok) = tokens.get(pos.saturating_add(1)) else {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-claim",
            "claim is missing predicate and object",
        ));
    };
    let Some(obj_tok) = tokens.get(pos.saturating_add(2)) else {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-claim",
            "claim is missing object value",
        ));
    };

    let subject = subject_tok.text.clone();
    let predicate = pred_tok.text.clone();
    let value = token_to_value(obj_tok);
    pos = pos.saturating_add(3);

    let mut valid_time = mneme_core::ValidTime::always();
    let mut source: Option<String> = None;

    while pos < tokens.len() {
        match tokens[pos].as_str() {
            "valid" => {
                let Some(range_tok) = tokens.get(pos.saturating_add(1)) else {
                    return Err(DslDiagnostic::boxed_syntax(
                        loc,
                        "invalid-valid-time",
                        "`valid` clause requires `<start>..<end>`",
                    ));
                };
                valid_time = parse_valid_range(range_tok.as_str(), loc)?;
                pos = pos.saturating_add(2);
            }
            "source" => {
                let Some(src_tok) = tokens.get(pos.saturating_add(1)) else {
                    return Err(DslDiagnostic::boxed_syntax(
                        loc,
                        "invalid-source",
                        "`source` clause requires a reference",
                    ));
                };
                source = Some(src_tok.text.clone());
                pos = pos.saturating_add(2);
            }
            other => {
                return Err(DslDiagnostic::boxed_syntax(
                    loc,
                    "unexpected-token",
                    format!("unexpected token `{other}` in claim statement"),
                ));
            }
        }
    }

    Ok(Statement::Claim {
        verb,
        label,
        subject,
        predicate,
        value,
        valid_time,
        source,
        loc: loc.clone(),
    })
}

fn parse_ratify(tokens: &[Token], loc: &SourceLoc) -> Result<Statement, Box<DslDiagnostic>> {
    if tokens.len() < 2 {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-ratify",
            "expected `ratify <target> [by <actor>] [because <rationale>]`",
        ));
    }
    let target = tokens[1].text.clone();
    let mut actor: Option<String> = None;
    let mut rationale: Option<String> = None;
    let mut pos: usize = 2;
    while pos < tokens.len() {
        match tokens[pos].as_str() {
            "by" => {
                let Some(val) = tokens.get(pos.saturating_add(1)) else {
                    return Err(DslDiagnostic::boxed_syntax(
                        loc,
                        "invalid-ratify",
                        "`by` clause requires an actor name",
                    ));
                };
                actor = Some(val.text.clone());
                pos = pos.saturating_add(2);
            }
            "because" => {
                let Some(val) = tokens.get(pos.saturating_add(1)) else {
                    return Err(DslDiagnostic::boxed_syntax(
                        loc,
                        "invalid-ratify",
                        "`because` clause requires a rationale",
                    ));
                };
                rationale = Some(val.text.clone());
                pos = pos.saturating_add(2);
            }
            other => {
                return Err(DslDiagnostic::boxed_syntax(
                    loc,
                    "unexpected-token",
                    format!("unexpected token `{other}` in `ratify` statement"),
                ));
            }
        }
    }
    Ok(Statement::Ratify {
        target,
        actor,
        rationale,
        loc: loc.clone(),
    })
}

fn parse_defeat(tokens: &[Token], loc: &SourceLoc) -> Result<Statement, Box<DslDiagnostic>> {
    let mut pos: usize = 1;
    let label = if let Some(tok) = tokens.get(pos)
        && !tok.is_quoted
        && let Some(lbl) = tok.text.strip_suffix(':')
    {
        pos = pos.saturating_add(1);
        Some(lbl.to_owned())
    } else {
        None
    };
    let Some(target_tok) = tokens.get(pos) else {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-defeat",
            "expected `defeat [label:] <target> because <reason_ref>`",
        ));
    };
    let Some(kw_tok) = tokens.get(pos.saturating_add(1)) else {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-defeat",
            "expected `because <reason_ref>` in `defeat` statement",
        ));
    };
    if kw_tok.as_str() != "because" {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-defeat",
            format!("expected `because`, found `{}`", kw_tok.as_str()),
        ));
    }
    let Some(reason_tok) = tokens.get(pos.saturating_add(2)) else {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-defeat",
            "missing reason reference after `because`",
        ));
    };
    if tokens.len() != pos.saturating_add(3) {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-defeat",
            "unexpected trailing tokens in `defeat` statement",
        ));
    }
    Ok(Statement::Defeat {
        label,
        target: target_tok.text.clone(),
        reason: reason_tok.text.clone(),
        loc: loc.clone(),
    })
}

fn parse_event_statement(
    lines: &[&str],
    start_idx: usize,
    base_line: u64,
    file: &str,
) -> Result<(Statement, usize), (Box<DslDiagnostic>, usize)> {
    let start_line = base_line.saturating_add(start_idx as u64);
    let loc = SourceLoc {
        file: file.to_owned(),
        line: start_line,
        col: 1,
    };

    let mut combined = String::new();
    let mut scan = start_idx;
    let mut has_found_close = false;
    while scan < lines.len() {
        let stripped = strip_line_comment(lines[scan]).trim();
        if !combined.is_empty() {
            combined.push(' ');
        }
        combined.push_str(stripped);
        scan = scan.saturating_add(1);
        if combined.contains('}') {
            has_found_close = true;
            break;
        }
    }
    if !has_found_close {
        return Err((
            DslDiagnostic::boxed_syntax(&loc, "unclosed-event", "unclosed `event { ... }` block"),
            scan,
        ));
    }

    let Some((header_raw, body_and_tail)) = combined.split_once('{') else {
        return Err((
            DslDiagnostic::boxed_syntax(
                &loc,
                "invalid-event",
                "expected `event <id> at <timestamp> { ... }`",
            ),
            scan,
        ));
    };
    let Some((body_raw, tail_raw)) = body_and_tail.split_once('}') else {
        return Err((
            DslDiagnostic::boxed_syntax(&loc, "unclosed-event", "missing `}` in `event` block"),
            scan,
        ));
    };
    if !tail_raw.trim().is_empty() {
        return Err((
            DslDiagnostic::boxed_syntax(
                &loc,
                "invalid-event",
                "unexpected tokens after `}` in `event` block",
            ),
            scan,
        ));
    }

    let header_tokens = tokenize(header_raw.trim(), &loc).map_err(|d| (d, scan))?;
    if header_tokens.len() < 4 || header_tokens[2].as_str() != "at" {
        return Err((
            DslDiagnostic::boxed_syntax(
                &loc,
                "invalid-event",
                "expected `event <id> at <timestamp> [proposed|accepted] { ... }`",
            ),
            scan,
        ));
    }
    let id = header_tokens[1].text.clone();
    let at = parse_timestamp(header_tokens[3].as_str(), &loc).map_err(|d| (d, scan))?;
    let authority = match header_tokens.get(4).map(Token::as_str) {
        None | Some("proposed") => EventAuthority::Proposed,
        Some("accepted") => EventAuthority::Accepted,
        Some(other) => {
            return Err((
                DslDiagnostic::boxed_syntax(
                    &loc,
                    "invalid-event",
                    format!(
                        "unknown event authority `{other}` (expected `proposed` or `accepted`)"
                    ),
                ),
                scan,
            ));
        }
    };
    if header_tokens.len() > 5 {
        return Err((
            DslDiagnostic::boxed_syntax(
                &loc,
                "invalid-event",
                "unexpected trailing event header tokens",
            ),
            scan,
        ));
    }

    let mut actions = Vec::with_capacity(body_raw.split(';').count());
    for segment in body_raw.split(';') {
        let trimmed = segment.trim();
        if trimmed.is_empty() {
            continue;
        }
        let action_tokens = tokenize(trimmed, &loc).map_err(|d| (d, scan))?;
        if action_tokens.len() != 4 {
            return Err((
                DslDiagnostic::boxed_syntax(
                    &loc,
                    "invalid-event-action",
                    "expected `sets <subject> <predicate> <object>` or `terminates <subject> <predicate> <object>`",
                ),
                scan,
            ));
        }
        let kind = match action_tokens[0].as_str() {
            "sets" => mneme_memory::FluentTransitionKind::Initiates,
            "terminates" => mneme_memory::FluentTransitionKind::Terminates,
            other => {
                return Err((
                    DslDiagnostic::boxed_syntax(
                        &loc,
                        "invalid-event-action",
                        format!("unknown event action `{other}` (expected `sets` or `terminates`)"),
                    ),
                    scan,
                ));
            }
        };
        actions.push(EventAction {
            kind,
            subject: action_tokens[1].text.clone(),
            predicate: action_tokens[2].text.clone(),
            value: token_to_value(&action_tokens[3]),
            loc: loc.clone(),
        });
    }
    if actions.is_empty() {
        return Err((
            DslDiagnostic::boxed_syntax(
                &loc,
                "empty-event",
                "event block must contain at least one `sets` or `terminates` action",
            ),
            scan,
        ));
    }

    Ok((
        Statement::Event {
            id,
            at,
            authority,
            actions,
            loc,
        },
        scan,
    ))
}

fn parse_valid_range(
    text: &str,
    loc: &SourceLoc,
) -> Result<mneme_core::ValidTime, Box<DslDiagnostic>> {
    let Some((start_raw, end_raw)) = text.split_once("..") else {
        let instant = parse_timestamp(text, loc)?;
        return Ok(mneme_core::ValidTime::Bounded {
            start: Some(instant),
            end: None,
        });
    };
    let start = if start_raw.trim().is_empty() {
        None
    } else {
        Some(parse_timestamp(start_raw.trim(), loc)?)
    };
    let end = if end_raw.trim().is_empty() {
        None
    } else {
        Some(parse_timestamp(end_raw.trim(), loc)?)
    };
    if let (Some(lo), Some(hi)) = (start, end)
        && lo.nanos() >= hi.nanos()
    {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-valid-time",
            "half-open `valid <start>..<end>` requires `start < end`",
        ));
    }
    Ok(mneme_core::ValidTime::Bounded { start, end })
}

fn parse_timestamp(
    text: &str,
    loc: &SourceLoc,
) -> Result<mneme_core::Timestamp, Box<DslDiagnostic>> {
    if let Ok(ts) = mneme_core::Timestamp::parse(text) {
        return Ok(ts);
    }
    if let Ok(nanos) = text.parse::<i64>() {
        return Ok(mneme_core::Timestamp::from_nanos(nanos));
    }
    Err(DslDiagnostic::boxed_syntax(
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

fn tokenize(input: &str, loc: &SourceLoc) -> Result<Vec<Token>, Box<DslDiagnostic>> {
    let mut tokens = Vec::with_capacity(input.chars().count());
    let mut chars = input.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        if ch == '"' {
            chars.next();
            let mut buf = String::new();
            let mut is_closed = false;
            while let Some(c) = chars.next() {
                if c == '\\' {
                    let Some(escaped) = chars.next() else {
                        break;
                    };
                    buf.push(match escaped {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        other => other,
                    });
                } else if c == '"' {
                    is_closed = true;
                    break;
                } else {
                    buf.push(c);
                }
            }
            if !is_closed {
                return Err(DslDiagnostic::boxed_syntax(
                    loc,
                    "unterminated-string",
                    "unterminated quoted string literal",
                ));
            }
            tokens.push(Token {
                text: buf,
                is_quoted: true,
            });
            continue;
        }
        let mut buf = String::new();
        while let Some(&c) = chars.peek() {
            if c.is_whitespace() {
                break;
            }
            buf.push(c);
            chars.next();
        }
        tokens.push(Token {
            text: buf,
            is_quoted: false,
        });
    }
    Ok(tokens)
}

fn parse_rule_statement(text: &str, loc: &SourceLoc) -> Result<Statement, Box<DslDiagnostic>> {
    let trimmed = text.trim().strip_suffix('.').unwrap_or(text.trim()).trim();
    let Some((head_raw, body_raw)) = trimmed.split_once(":-") else {
        return Err(DslDiagnostic::boxed_syntax(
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
) -> Result<Vec<mneme_datalog::Literal>, Box<DslDiagnostic>> {
    let body_parts = split_top_level(body_raw, ',', loc)?;
    if body_parts.is_empty() {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-rule",
            "rule body must contain at least one literal",
        ));
    }
    let mut body = Vec::with_capacity(body_parts.len());
    for part in body_parts {
        let piece = part.trim();
        if piece.is_empty() {
            continue;
        }
        body.push(parse_datalog_literal(piece, loc)?);
    }
    if body.is_empty() {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-rule",
            "rule body must contain at least one literal",
        ));
    }
    Ok(body)
}

fn parse_rule_head_and_actions(
    rule_id: String,
    head_raw: &str,
    body: Vec<mneme_datalog::Literal>,
    loc: &SourceLoc,
) -> Result<mneme_datalog::Rule, Box<DslDiagnostic>> {
    if let Some((head_part, with_part)) = split_top_level_keyword(head_raw, " with ") {
        let (head, lattice_merge) = parse_head_with_optional_merge(head_part.trim(), loc)?;
        let actions = parse_action_list(with_part.trim(), loc)?;
        let mut rule = mneme_datalog::Rule::new(rule_id, head, body).with_actions(actions);
        if let Some(merge) = lattice_merge {
            rule = rule.with_lattice_merge(merge);
        }
        return Ok(rule);
    }
    if head_raw.starts_with("union(") && head_raw.ends_with(')') {
        return parse_union_head_rule(rule_id, head_raw, body, loc);
    }
    if head_raw.starts_with("make(") && head_raw.ends_with(')') {
        return parse_make_head_rule(rule_id, head_raw, body, loc);
    }
    let (head, lattice_merge) = parse_head_with_optional_merge(head_raw, loc)?;
    let mut rule = mneme_datalog::Rule::new(rule_id, head, body);
    if let Some(merge) = lattice_merge {
        rule = rule.with_lattice_merge(merge);
    }
    Ok(rule)
}

fn split_top_level_keyword<'a>(input: &'a str, needle: &str) -> Option<(&'a str, &'a str)> {
    let bytes = input.as_bytes();
    let needle_bytes = needle.as_bytes();
    let mut depth: u32 = 0;
    let mut is_in_quote = false;
    let mut is_escaped = false;
    let mut idx = 0_usize;
    while idx < bytes.len() {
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
            return Some((
                &input[..idx],
                &input[idx.saturating_add(needle_bytes.len())..],
            ));
        }
        idx = idx.saturating_add(1);
    }
    None
}

fn parse_action_list(
    raw: &str,
    loc: &SourceLoc,
) -> Result<Vec<mneme_datalog::Action>, Box<DslDiagnostic>> {
    let parts = split_top_level(raw, ',', loc)?;
    if parts.is_empty() {
        return Err(DslDiagnostic::boxed_syntax(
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
) -> Result<mneme_datalog::Action, Box<DslDiagnostic>> {
    if let Some(inner) = text
        .strip_prefix("union(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let args = split_top_level(inner, ',', loc)?;
        if args.len() != 2 {
            return Err(DslDiagnostic::boxed_syntax(
                loc,
                "invalid-union-action",
                "expected `union(<lhs>, <rhs>)` with exactly 2 arguments",
            ));
        }
        let left = parse_term_expr(args[0].trim(), 0, loc)?;
        let right = parse_term_expr(args[1].trim(), 0, loc)?;
        return match (left, right) {
            (mneme_datalog::TermExpr::Leaf(l), mneme_datalog::TermExpr::Leaf(r)) => {
                Ok(mneme_datalog::Action::Union { left: l, right: r })
            }
            (l, r) => Ok(mneme_datalog::Action::UnionExpr { left: l, right: r }),
        };
    }
    if let Some(inner) = text.strip_prefix("make(").and_then(|s| s.strip_suffix(')')) {
        let (constructor, ctor_args, bind) = parse_make_inner(inner, loc)?;
        return Ok(mneme_datalog::Action::Make {
            constructor,
            args: ctor_args,
            bind,
        });
    }
    Err(DslDiagnostic::boxed_syntax(
        loc,
        "invalid-egraph-action",
        format!("unsupported e-graph action `{text}` (expected `union(...)` or `make(...)`)"),
    ))
}

fn parse_union_head_rule(
    rule_id: String,
    head_raw: &str,
    body: Vec<mneme_datalog::Literal>,
    loc: &SourceLoc,
) -> Result<mneme_datalog::Rule, Box<DslDiagnostic>> {
    let action = parse_single_action(head_raw, loc)?;
    match action {
        mneme_datalog::Action::Union { left, right } => {
            Ok(mneme_datalog::Rule::union(rule_id, left, right, body))
        }
        mneme_datalog::Action::UnionExpr { left, right } => {
            Ok(mneme_datalog::Rule::union_expr(rule_id, left, right, body))
        }
        mneme_datalog::Action::Make { .. } => Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-union-head",
            "expected `union(<lhs>, <rhs>)` head",
        )),
    }
}

fn parse_make_head_rule(
    rule_id: String,
    head_raw: &str,
    body: Vec<mneme_datalog::Literal>,
    loc: &SourceLoc,
) -> Result<mneme_datalog::Rule, Box<DslDiagnostic>> {
    let inner = head_raw
        .strip_prefix("make(")
        .and_then(|s| s.strip_suffix(')'))
        .ok_or_else(|| {
            DslDiagnostic::boxed_syntax(loc, "invalid-make-head", "expected `make(ctor(...), Var)`")
        })?;
    let (constructor, ctor_args, bind) = parse_make_inner(inner, loc)?;
    let bind_var = bind.clone().unwrap_or_else(|| "__egraph_made".to_owned());
    let head = mneme_datalog::Atom::new(
        "egraph_node",
        vec![
            mneme_datalog::Term::constant(mneme_core::Value::symbol(constructor.clone())),
            mneme_datalog::Term::var(bind_var.clone()),
        ],
    );
    Ok(mneme_datalog::Rule::make(
        rule_id,
        head,
        constructor,
        ctor_args,
        Some(bind_var),
        body,
    ))
}

fn parse_make_inner(
    inner: &str,
    loc: &SourceLoc,
) -> Result<(String, Vec<mneme_datalog::TermExpr>, Option<String>), Box<DslDiagnostic>> {
    let parts = split_top_level(inner, ',', loc)?;
    if parts.is_empty() || parts.len() > 2 {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-make-action",
            "expected `make(ctor(arg1, ...))` or `make(ctor(arg1, ...), BindVar)`",
        ));
    }
    let expr = parse_term_expr(parts[0].trim(), 0, loc)?;
    let mneme_datalog::TermExpr::Apply { constructor, args } = expr else {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-make-action",
            "first argument to `make(...)` must be a constructor application `ctor(arg1, ...)`",
        ));
    };
    let bind = if parts.len() == 2 {
        let var_name = parts[1].trim();
        let first = var_name.chars().next().unwrap_or('a');
        if !first.is_ascii_uppercase() && first != '_' {
            return Err(DslDiagnostic::boxed_syntax(
                loc,
                "invalid-make-bind",
                format!("`make` bind target `{var_name}` must be a variable name"),
            ));
        }
        Some(var_name.to_owned())
    } else {
        None
    };
    Ok((constructor, args, bind))
}

fn parse_head_with_optional_merge(
    text: &str,
    loc: &SourceLoc,
) -> Result<(mneme_datalog::Atom, Option<mneme_datalog::LatticeMerge>), Box<DslDiagnostic>> {
    let Some((pred_raw, rest)) = text.split_once('(') else {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-rule-atom",
            format!("expected `predicate(arg1, ...)` in rule, got `{text}`"),
        ));
    };
    let Some(inner) = rest.strip_suffix(')') else {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-rule-atom",
            format!("missing closing `)` in atom `{text}`"),
        ));
    };
    let predicate = pred_raw.trim();
    if predicate.is_empty() {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-rule-atom",
            "atom predicate name must not be empty",
        ));
    }
    let arg_parts = split_top_level(inner, ',', loc)?;
    let mut terms = Vec::with_capacity(arg_parts.len());
    let mut lattice_merge: Option<mneme_datalog::LatticeMerge> = None;
    for arg in arg_parts {
        let trimmed = arg.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(merge_inner) = trimmed
            .strip_prefix("merge(")
            .and_then(|s| s.strip_suffix(')'))
        {
            if lattice_merge.is_some() {
                return Err(DslDiagnostic::boxed_syntax(
                    loc,
                    "duplicate-lattice-merge",
                    "at most one `merge(...)` lattice column is permitted per rule head",
                ));
            }
            let merge_parts = split_top_level(merge_inner, ',', loc)?;
            if merge_parts.len() != 2 {
                return Err(DslDiagnostic::boxed_syntax(
                    loc,
                    "invalid-lattice-merge",
                    "expected `merge(max|min|set-union, <term>)`",
                ));
            }
            let op = match merge_parts[0].trim() {
                "max" => mneme_datalog::LatticeOp::Max,
                "min" => mneme_datalog::LatticeOp::Min,
                "set-union" | "set_union" => mneme_datalog::LatticeOp::SetUnion,
                other => {
                    return Err(DslDiagnostic::boxed_syntax(
                        loc,
                        "invalid-lattice-op",
                        format!(
                            "unknown lattice merge op `{other}` (expected `max`, `min`, or `set-union`)"
                        ),
                    ));
                }
            };
            let column = u32::try_from(terms.len()).map_err(|_| {
                DslDiagnostic::boxed_syntax(
                    loc,
                    "invalid-lattice-merge",
                    "lattice column index exceeds u32",
                )
            })?;
            terms.push(parse_datalog_term(merge_parts[1].trim(), loc)?);
            lattice_merge = Some(mneme_datalog::LatticeMerge { column, op });
        } else {
            terms.push(parse_datalog_term(trimmed, loc)?);
        }
    }
    Ok((mneme_datalog::Atom::new(predicate, terms), lattice_merge))
}

fn parse_extract_statement(text: &str, loc: &SourceLoc) -> Result<Statement, Box<DslDiagnostic>> {
    let trimmed = text.trim().strip_suffix('.').unwrap_or(text.trim()).trim();
    if trimmed.is_empty() {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-extract",
            "expected `extract <expr> [stratum accepted|proposed] [weight <ctor>=<cost> ...]`",
        ));
    }
    let (expr_raw, rest_raw) = split_first_expr(trimmed, loc)?;
    let target = parse_term_expr(expr_raw.trim(), 0, loc)?;
    let mut stratum = mneme_datalog::EpistemicStatus::Proposed;
    let mut weights = std::collections::BTreeMap::new();
    let rest_tokens = tokenize(rest_raw, loc)?;
    let mut idx = 0_usize;
    while idx < rest_tokens.len() {
        match rest_tokens[idx].as_str() {
            "stratum" => {
                let Some(val) = rest_tokens.get(idx.saturating_add(1)) else {
                    return Err(DslDiagnostic::boxed_syntax(
                        loc,
                        "invalid-extract",
                        "missing stratum value after `stratum` (expected `accepted` or `proposed`)",
                    ));
                };
                stratum = match val.as_str() {
                    "accepted" | "certain" => mneme_datalog::EpistemicStatus::Accepted,
                    "proposed" | "shadow" => mneme_datalog::EpistemicStatus::Proposed,
                    other => {
                        return Err(DslDiagnostic::boxed_syntax(
                            loc,
                            "invalid-extract-stratum",
                            format!(
                                "invalid extract stratum `{other}` (expected `accepted` or `proposed`)"
                            ),
                        ));
                    }
                };
                idx = idx.saturating_add(2);
            }
            "weight" => {
                let Some(spec) = rest_tokens.get(idx.saturating_add(1)) else {
                    return Err(DslDiagnostic::boxed_syntax(
                        loc,
                        "invalid-extract-weight",
                        "missing `<ctor>=<u64>` after `weight`",
                    ));
                };
                let Some((ctor, cost_str)) = spec.as_str().split_once('=') else {
                    return Err(DslDiagnostic::boxed_syntax(
                        loc,
                        "invalid-extract-weight",
                        format!("expected `<ctor>=<u64>` weight, got `{}`", spec.as_str()),
                    ));
                };
                let ctor = ctor.trim();
                let cost = cost_str.trim().parse::<u64>().map_err(|_| {
                    DslDiagnostic::boxed_syntax(
                        loc,
                        "invalid-extract-weight",
                        format!("invalid integer cost `{cost_str}` for constructor `{ctor}`"),
                    )
                })?;
                if ctor.is_empty() {
                    return Err(DslDiagnostic::boxed_syntax(
                        loc,
                        "invalid-extract-weight",
                        "constructor name in `weight` must not be empty",
                    ));
                }
                weights.insert(ctor.to_owned(), cost);
                idx = idx.saturating_add(2);
            }
            other => {
                return Err(DslDiagnostic::boxed_syntax(
                    loc,
                    "invalid-extract",
                    format!("unexpected token `{other}` in `extract` statement"),
                ));
            }
        }
    }
    Ok(Statement::Extract {
        target,
        stratum,
        weights,
        loc: loc.clone(),
    })
}

fn split_first_expr<'a>(
    input: &'a str,
    loc: &SourceLoc,
) -> Result<(&'a str, &'a str), Box<DslDiagnostic>> {
    let bytes = input.as_bytes();
    let mut depth: u32 = 0;
    let mut is_in_quote = false;
    let mut is_escaped = false;
    let mut idx = 0_usize;
    while idx < bytes.len() {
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
                return Err(DslDiagnostic::boxed_syntax(
                    loc,
                    "unbalanced-paren",
                    "unmatched `)` in `extract` target",
                ));
            }
            depth = depth.saturating_sub(1);
        } else if ch.is_ascii_whitespace() && depth == 0 {
            return Ok((&input[..idx], input[idx..].trim()));
        }
        idx = idx.saturating_add(1);
    }
    if is_in_quote || depth != 0 {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "unbalanced-expr",
            "unclosed string or parenthesis in `extract` target",
        ));
    }
    Ok((input, ""))
}

pub fn parse_term_expr(
    text: &str,
    depth: u32,
    loc: &SourceLoc,
) -> Result<mneme_datalog::TermExpr, Box<DslDiagnostic>> {
    if depth > mneme_datalog::MAX_TERM_EXPR_DEPTH {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "term-expr-depth",
            format!(
                "nested constructor expression exceeds maximum depth {}",
                mneme_datalog::MAX_TERM_EXPR_DEPTH
            ),
        ));
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-rule-term",
            "empty term expression",
        ));
    }
    if !trimmed.starts_with('"')
        && let Some((ctor_raw, rest)) = trimmed.split_once('(')
    {
        let Some(inner) = rest.strip_suffix(')') else {
            return Err(DslDiagnostic::boxed_syntax(
                loc,
                "invalid-term-expr",
                format!("missing closing `)` in constructor expression `{trimmed}`"),
            ));
        };
        let ctor = ctor_raw.trim();
        if ctor.is_empty() {
            return Err(DslDiagnostic::boxed_syntax(
                loc,
                "invalid-term-expr",
                "constructor name must not be empty",
            ));
        }
        let arg_parts = split_top_level(inner, ',', loc)?;
        let mut args = Vec::with_capacity(arg_parts.len());
        for part in arg_parts {
            let piece = part.trim();
            if piece.is_empty() {
                continue;
            }
            args.push(parse_term_expr(piece, depth.saturating_add(1), loc)?);
        }
        return Ok(mneme_datalog::TermExpr::apply(ctor, args));
    }
    Ok(mneme_datalog::TermExpr::Leaf(parse_datalog_term(
        trimmed, loc,
    )?))
}

fn parse_datalog_literal(
    text: &str,
    loc: &SourceLoc,
) -> Result<mneme_datalog::Literal, Box<DslDiagnostic>> {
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

fn try_parse_compare(
    text: &str,
    loc: &SourceLoc,
) -> Result<Option<mneme_datalog::Literal>, Box<DslDiagnostic>> {
    let ops = [
        ("!=", mneme_datalog::CompareOp::Ne),
        ("==", mneme_datalog::CompareOp::Eq),
        ("<=", mneme_datalog::CompareOp::Le),
        (">=", mneme_datalog::CompareOp::Ge),
        ("<", mneme_datalog::CompareOp::Lt),
        (">", mneme_datalog::CompareOp::Gt),
    ];
    if text.contains('(') {
        return Ok(None);
    }
    for (sym, op) in ops {
        if let Some((lhs, rhs)) = text.split_once(sym) {
            let left = parse_datalog_term(lhs.trim(), loc)?;
            let right = parse_datalog_term(rhs.trim(), loc)?;
            return Ok(Some(mneme_datalog::Literal::Compare { op, left, right }));
        }
    }
    Ok(None)
}

fn parse_datalog_atom(
    text: &str,
    loc: &SourceLoc,
) -> Result<mneme_datalog::Atom, Box<DslDiagnostic>> {
    let Some((pred_raw, rest)) = text.split_once('(') else {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-rule-atom",
            format!("expected `predicate(arg1, ...)` in rule, got `{text}`"),
        ));
    };
    let Some(inner) = rest.strip_suffix(')') else {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-rule-atom",
            format!("missing closing `)` in atom `{text}`"),
        ));
    };
    let predicate = pred_raw.trim();
    if predicate.is_empty() {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-rule-atom",
            "atom predicate name must not be empty",
        ));
    }
    let arg_parts = split_top_level(inner, ',', loc)?;
    let mut terms = Vec::with_capacity(arg_parts.len());
    for arg in arg_parts {
        let trimmed = arg.trim();
        if trimmed.is_empty() {
            continue;
        }
        terms.push(parse_datalog_term(trimmed, loc)?);
    }
    Ok(mneme_datalog::Atom::new(predicate, terms))
}

fn parse_datalog_term(
    text: &str,
    loc: &SourceLoc,
) -> Result<mneme_datalog::Term, Box<DslDiagnostic>> {
    if text.is_empty() {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "invalid-rule-term",
            "empty term in rule atom",
        ));
    }
    if let Some(inner) = text.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return Ok(mneme_datalog::Term::constant(mneme_core::Value::string(
            inner.to_owned(),
        )));
    }
    if let Ok(num) = text.parse::<i64>() {
        return Ok(mneme_datalog::Term::constant(mneme_core::Value::integer(
            num,
        )));
    }
    let first = text.chars().next().unwrap_or('a');
    if first.is_ascii_uppercase() || first == '_' {
        return Ok(mneme_datalog::Term::var(text));
    }
    Ok(mneme_datalog::Term::constant(mneme_core::Value::symbol(
        text,
    )))
}

fn split_top_level(
    input: &str,
    delimiter: char,
    loc: &SourceLoc,
) -> Result<Vec<String>, Box<DslDiagnostic>> {
    let mut parts = Vec::with_capacity(input.matches(delimiter).count().saturating_add(1));
    let mut current = String::new();
    let mut depth: u32 = 0;
    let mut is_in_quote = false;
    let mut is_escaped = false;

    for ch in input.chars() {
        if is_in_quote {
            current.push(ch);
            if is_escaped {
                is_escaped = false;
            } else if ch == '\\' {
                is_escaped = true;
            } else if ch == '"' {
                is_in_quote = false;
            }
            continue;
        }
        if ch == '"' {
            is_in_quote = true;
            current.push(ch);
        } else if ch == '(' {
            depth = depth.saturating_add(1);
            current.push(ch);
        } else if ch == ')' {
            if depth == 0 {
                return Err(DslDiagnostic::boxed_syntax(
                    loc,
                    "unbalanced-paren",
                    "unmatched `)` in rule",
                ));
            }
            depth = depth.saturating_sub(1);
            current.push(ch);
        } else if ch == delimiter && depth == 0 {
            parts.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    if is_in_quote || depth != 0 {
        return Err(DslDiagnostic::boxed_syntax(
            loc,
            "unbalanced-rule",
            "unclosed string or parenthesis in rule",
        ));
    }
    if !current.trim().is_empty() {
        parts.push(current);
    }
    Ok(parts)
}

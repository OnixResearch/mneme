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
            _ => SourceFormat::Mneme,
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
            let mut statements = Vec::new();
            let mut errors = Vec::new();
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
    let mut statements = Vec::new();
    let mut errors = Vec::new();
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
    let mut in_quote = false;
    let mut escaped = false;
    let mut idx = 0_usize;
    while idx < bytes.len() {
        let ch = bytes[idx];
        if in_quote {
            if escaped {
                escaped = false;
            } else if ch == b'\\' {
                escaped = true;
            } else if ch == b'"' {
                in_quote = false;
            }
            idx = idx.saturating_add(1);
            continue;
        }
        if ch == b'"' {
            in_quote = true;
            idx = idx.saturating_add(1);
            continue;
        }
        if ch == b'#' {
            return &line[..idx];
        }
        if ch == b'/' && idx.saturating_add(1) < bytes.len() && bytes[idx + 1] == b'/' {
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
    let mut found_close = false;
    while scan < lines.len() {
        let stripped = strip_line_comment(lines[scan]).trim();
        if !combined.is_empty() {
            combined.push(' ');
        }
        combined.push_str(stripped);
        scan = scan.saturating_add(1);
        if combined.contains('}') {
            found_close = true;
            break;
        }
    }
    if !found_close {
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

    let mut actions = Vec::new();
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
    let mut tokens = Vec::new();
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
    let head = parse_datalog_atom(head_raw.trim(), loc)?;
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
    let rule_id = format!("dsl-rule-line-{}", loc.line);
    Ok(Statement::Rule {
        raw: text.to_owned(),
        rule: mneme_datalog::Rule::new(rule_id, head, body),
        loc: loc.clone(),
    })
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
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut depth: u32 = 0;
    let mut in_quote = false;
    let mut escaped = false;

    for ch in input.chars() {
        if in_quote {
            current.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_quote = false;
            }
            continue;
        }
        if ch == '"' {
            in_quote = true;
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
    if in_quote || depth != 0 {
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

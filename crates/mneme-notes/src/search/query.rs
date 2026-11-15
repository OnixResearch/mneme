const QUERY_ATOM_LIMIT: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Parsed {
    clauses: Vec<Vec<Predicate>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Predicate {
    Text(String),
    Not(Box<Predicate>),
    Tag(String),
    Path(String),
    File(String),
    Task { is_done: bool },
    Line(Vec<String>),
    Regex(super::regex::Pattern),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum MatchError {
    Source(String),
    RegexWork,
}

pub(super) fn title_matches(entry: &crate::vault::Entry, parsed: &Parsed) -> bool {
    parsed.clauses.iter().flatten().any(|predicate| {
        matches!(predicate, Predicate::Text(term) if entry.lower_title.contains(term))
    })
}

pub(super) fn path_matches(entry: &crate::vault::Entry, parsed: &Parsed) -> bool {
    parsed.clauses.iter().flatten().any(|predicate| match predicate {
        Predicate::Text(term) => entry.lower_path.contains(term),
        Predicate::Path(path) => entry.lower_path.contains(path),
        Predicate::File(file) => entry
            .lower_path
            .rsplit('/')
            .next()
            .is_some_and(|name| name.contains(file)),
        Predicate::Not(_) | Predicate::Tag(_) | Predicate::Task { .. }
        | Predicate::Line(_) | Predicate::Regex(_) => false,
    })
}

enum Token {
    Word(String, bool),
    Phrase(String, bool),
    Field(String, String, bool),
    Regex(String),
    Or,
}

/// Parse `AND` terms, quoted phrases, `OR`, negated terms and note filters.
pub(super) fn parse(source: &str) -> Result<Parsed, super::Refusal> {
    let tokens = lex(source)?;
    let mut clauses = Vec::with_capacity(4);
    let mut current = Vec::with_capacity(tokens.len());
    let mut line_terms: Option<Vec<String>> = None;
    let mut atom_count = 0_usize;
    for token in tokens {
        match token {
            Token::Or => {
                flush_line(&mut line_terms, &mut current, &mut atom_count)?;
                if current.is_empty() {
                    return Err(syntax("OR needs a term on both sides"));
                }
                clauses.push(std::mem::take(&mut current));
            }
            Token::Field(field, value, is_negated) if field == "line" => {
                flush_line(&mut line_terms, &mut current, &mut atom_count)?;
                if is_negated {
                    return Err(syntax("line: cannot be negated"));
                }
                if value.is_empty() {
                    return Err(syntax("line: needs at least one term"));
                }
                line_terms = Some(vec![value.to_lowercase()]);
            }
            Token::Word(value, is_negated) | Token::Phrase(value, is_negated) => {
                if let Some(terms) = line_terms.as_mut() {
                    if is_negated {
                        return Err(syntax("a term inside line: cannot be negated"));
                    }
                    terms.push(value.to_lowercase());
                } else {
                    let predicate = Predicate::Text(value.to_lowercase());
                    push(&mut current, negate(predicate, is_negated), &mut atom_count)?;
                }
            }
            Token::Field(field, value, is_negated) => {
                flush_line(&mut line_terms, &mut current, &mut atom_count)?;
                if is_negated {
                    return Err(syntax("field operators cannot be negated"));
                }
                let predicate = field_predicate(&field, &value)?;
                push(&mut current, predicate, &mut atom_count)?;
            }
            Token::Regex(pattern) => {
                flush_line(&mut line_terms, &mut current, &mut atom_count)?;
                let compiled = super::regex::parse(&pattern).map_err(syntax)?;
                push(&mut current, Predicate::Regex(compiled), &mut atom_count)?;
            }
        }
    }
    flush_line(&mut line_terms, &mut current, &mut atom_count)?;
    if current.is_empty() {
        return Err(syntax("query must end with a search term"));
    }
    clauses.push(current);
    Ok(Parsed { clauses })
}

fn syntax(reason: impl Into<String>) -> super::Refusal {
    super::Refusal::Syntax(reason.into())
}

fn push(
    predicates: &mut Vec<Predicate>,
    predicate: Predicate,
    atom_count: &mut usize,
) -> Result<(), super::Refusal> {
    *atom_count = atom_count.saturating_add(1);
    if *atom_count > QUERY_ATOM_LIMIT {
        return Err(syntax(format!("query exceeds {QUERY_ATOM_LIMIT} terms")));
    }
    predicates.push(predicate);
    Ok(())
}

fn negate(predicate: Predicate, is_negated: bool) -> Predicate {
    if is_negated {
        Predicate::Not(Box::new(predicate))
    } else {
        predicate
    }
}

fn flush_line(
    terms: &mut Option<Vec<String>>,
    predicates: &mut Vec<Predicate>,
    atom_count: &mut usize,
) -> Result<(), super::Refusal> {
    let Some(terms) = terms.take() else {
        return Ok(());
    };
    push(predicates, Predicate::Line(terms), atom_count)
}

fn field_predicate(field: &str, value: &str) -> Result<Predicate, super::Refusal> {
    if value.is_empty() {
        return Err(syntax(format!("{field}: needs a value")));
    }
    let value = value.to_lowercase();
    match field {
        "tag" => Ok(Predicate::Tag(value)),
        "path" => Ok(Predicate::Path(value)),
        "file" => Ok(Predicate::File(value)),
        "task" => match value.as_str() {
            "open" => Ok(Predicate::Task { is_done: false }),
            "done" => Ok(Predicate::Task { is_done: true }),
            _ => Err(syntax("task: accepts only open or done")),
        },
        other => Ok(Predicate::Text(format!("{other}:{value}"))),
    }
}

fn lex(source: &str) -> Result<Vec<Token>, super::Refusal> {
    let characters: Vec<char> = source.chars().collect();
    let mut tokens = Vec::with_capacity(characters.len() / 2);
    let mut position = 0_usize;
    while position < characters.len() {
        skip_space(&characters, &mut position);
        if position >= characters.len() {
            break;
        }
        let is_negated = characters.get(position) == Some(&'-');
        if is_negated {
            position = position.saturating_add(1);
        }
        if position >= characters.len() {
            return Err(syntax("- needs a term after it"));
        }
        let token = match characters.get(position) {
            Some('"') => Token::Phrase(read_quoted(&characters, &mut position)?, is_negated),
            Some('/') => {
                if is_negated {
                    return Err(syntax("regular expressions cannot be negated"));
                }
                Token::Regex(read_regex(&characters, &mut position)?)
            }
            Some(_) => read_word(&characters, &mut position, is_negated)?,
            None => return Err(syntax("query ended unexpectedly")),
        };
        tokens.push(token);
    }
    if tokens.is_empty() {
        return Err(super::Refusal::Empty);
    }
    Ok(tokens)
}

fn skip_space(characters: &[char], position: &mut usize) {
    while characters.get(*position).is_some_and(|character| character.is_whitespace()) {
        *position = position.saturating_add(1);
    }
}

fn read_quoted(characters: &[char], position: &mut usize) -> Result<String, super::Refusal> {
    *position = position.saturating_add(1);
    let mut phrase = String::new();
    while let Some(character) = characters.get(*position).copied() {
        *position = position.saturating_add(1);
        match character {
            '"' if phrase.is_empty() => return Err(syntax("quoted phrase must not be empty")),
            '"' => return Ok(phrase),
            '\\' => phrase.push(read_quote_escape(characters, position)?),
            other => phrase.push(other),
        }
    }
    Err(syntax("quoted phrase is not closed"))
}

fn read_quote_escape(
    characters: &[char],
    position: &mut usize,
) -> Result<char, super::Refusal> {
    let escaped = characters
        .get(*position)
        .copied()
        .ok_or_else(|| syntax("quoted phrase ends with an escape"))?;
    *position = position.saturating_add(1);
    match escaped {
        '"' | '\\' => Ok(escaped),
        _ => Err(syntax("quoted phrases only escape quotes and backslashes")),
    }
}

fn read_regex(characters: &[char], position: &mut usize) -> Result<String, super::Refusal> {
    *position = position.saturating_add(1);
    let mut pattern = String::new();
    while let Some(character) = characters.get(*position).copied() {
        *position = position.saturating_add(1);
        match character {
            '/' => return Ok(pattern),
            '\\' => {
                pattern.push(character);
                let escaped = characters
                    .get(*position)
                    .copied()
                    .ok_or_else(|| syntax("regular expression ends with an escape"))?;
                *position = position.saturating_add(1);
                pattern.push(escaped);
            }
            other => pattern.push(other),
        }
    }
    Err(syntax("regular expression must end with /"))
}

fn read_word(
    characters: &[char],
    position: &mut usize,
    is_negated: bool,
) -> Result<Token, super::Refusal> {
    let mut name = String::new();
    while let Some(character) = characters.get(*position).copied() {
        if character.is_whitespace() || character == ':' {
            break;
        }
        name.push(character);
        *position = position.saturating_add(1);
    }
    if characters.get(*position) == Some(&':') {
        return read_field(characters, position, name, is_negated);
    }
    if name.is_empty() {
        return Err(syntax("query term is empty"));
    }
    if name == "OR" && !is_negated {
        return Ok(Token::Or);
    }
    Ok(Token::Word(name, is_negated))
}

fn read_field(
    characters: &[char],
    position: &mut usize,
    name: String,
    is_negated: bool,
) -> Result<Token, super::Refusal> {
    *position = position.saturating_add(1);
    let value = if characters.get(*position) == Some(&'"') {
        read_quoted(characters, position)?
    } else {
        let mut value = String::new();
        while let Some(character) = characters.get(*position).copied() {
            if character.is_whitespace() {
                break;
            }
            value.push(character);
            *position = position.saturating_add(1);
        }
        value
    };
    match name.as_str() {
        "tag" | "path" | "file" | "line" | "task" => {
            Ok(Token::Field(name, value, is_negated))
        }
        _ => Ok(Token::Word(format!("{name}:{value}"), is_negated)),
    }
}

/// Whether every clause is false, one is true, or some source was unavailable.
pub(super) fn matches_entry(
    entry: &crate::vault::Entry,
    parsed: &Parsed,
    work: &mut usize,
) -> Result<bool, MatchError> {
    let mut unknown = None;
    for clause in &parsed.clauses {
        match matches_clause(entry, clause, work) {
            Ok(true) => return Ok(true),
            Ok(false) => {}
            Err(error) => unknown = unknown.or(Some(error)),
        }
    }
    match unknown {
        Some(error) => Err(error),
        None => Ok(false),
    }
}

fn matches_clause(
    entry: &crate::vault::Entry,
    clause: &[Predicate],
    work: &mut usize,
) -> Result<bool, MatchError> {
    let mut unknown = None;
    for predicate in clause {
        match matches_predicate(entry, predicate, work) {
            Ok(true) => {}
            Ok(false) => return Ok(false),
            Err(error) => unknown = unknown.or(Some(error)),
        }
    }
    match unknown {
        Some(error) => Err(error),
        None => Ok(true),
    }
}

fn matches_predicate(
    entry: &crate::vault::Entry,
    predicate: &Predicate,
    work: &mut usize,
) -> Result<bool, MatchError> {
    match predicate {
        Predicate::Text(term) => text_matches(entry, term),
        Predicate::Not(inner) => matches_predicate(entry, inner, work).map(|found| !found),
        Predicate::Tag(tag) => {
            require_source(entry)?;
            Ok(entry.tags.iter().any(|candidate| candidate == tag))
        }
        Predicate::Path(path) => Ok(entry.lower_path.contains(path)),
        Predicate::File(file) => Ok(file_matches(entry, file)),
        Predicate::Task { is_done } => task_matches(entry, *is_done),
        Predicate::Line(terms) => line_group_matches(entry, terms),
        Predicate::Regex(pattern) => regex_matches(entry, pattern, work),
    }
}

fn text_matches(entry: &crate::vault::Entry, term: &str) -> Result<bool, MatchError> {
    if entry.lower_title.contains(term) || entry.lower_path.contains(term) {
        return Ok(true);
    }
    match &entry.body {
        crate::vault::Body::Indexed { lower, .. } => Ok(lower.contains(term)),
        crate::vault::Body::Skipped(reason) => Err(MatchError::Source(reason.clone())),
    }
}

fn require_source(entry: &crate::vault::Entry) -> Result<(), MatchError> {
    match &entry.body {
        crate::vault::Body::Indexed { .. } => Ok(()),
        crate::vault::Body::Skipped(reason) => Err(MatchError::Source(reason.clone())),
    }
}

fn file_matches(entry: &crate::vault::Entry, file: &str) -> bool {
    entry
        .lower_path
        .rsplit('/')
        .next()
        .is_some_and(|name| name.contains(file))
}

fn task_matches(entry: &crate::vault::Entry, is_done: bool) -> Result<bool, MatchError> {
    let (source, _) = body(entry)?;
    Ok(source
        .lines()
        .any(|line| crate::editing::tasks::state(line) == Some(is_done)))
}

fn line_group_matches(
    entry: &crate::vault::Entry,
    terms: &[String],
) -> Result<bool, MatchError> {
    let (source, lower) = body(entry)?;
    Ok(source
        .lines()
        .zip(lower.lines())
        .any(|(_, lowercase)| terms.iter().all(|term| lowercase.contains(term))))
}

fn regex_matches(
    entry: &crate::vault::Entry,
    pattern: &super::regex::Pattern,
    work: &mut usize,
) -> Result<bool, MatchError> {
    let (source, _) = body(entry)?;
    for line in source.lines() {
        match super::regex::is_match(pattern, line, work) {
            Ok(true) => return Ok(true),
            Ok(false) => {}
            Err(_) => return Err(MatchError::RegexWork),
        }
    }
    Ok(false)
}

fn body(entry: &crate::vault::Entry) -> Result<(&str, &str), MatchError> {
    match &entry.body {
        crate::vault::Body::Indexed { text, lower, .. } => Ok((text, lower)),
        crate::vault::Body::Skipped(reason) => Err(MatchError::Source(reason.clone())),
    }
}

pub(super) fn line_filters(
    entry: &crate::vault::Entry,
    parsed: &Parsed,
    work: &mut usize,
) -> Vec<bool> {
    parsed
        .clauses
        .iter()
        .map(|clause| {
            clause.iter().all(|predicate| match predicate {
                Predicate::Text(_) | Predicate::Line(_) | Predicate::Regex(_) => true,
                Predicate::Not(_) | Predicate::Tag(_) | Predicate::Path(_) | Predicate::File(_)
                | Predicate::Task { .. } => matches_predicate(entry, predicate, work)
                    .unwrap_or(false),
            })
        })
        .collect()
}

/// Whether a source line is one of the relevant lines for a successful note.
pub(super) fn relevant_line(
    lowercase: &str,
    line: &str,
    parsed: &Parsed,
    eligible: &[bool],
    work: &mut usize,
) -> Result<bool, MatchError> {
    for (clause, is_eligible) in parsed.clauses.iter().zip(eligible) {
        if !is_eligible {
            continue;
        }
        let mut is_line_match = false;
        for predicate in clause {
            match predicate {
                Predicate::Text(term) => is_line_match |= lowercase.contains(term),
                Predicate::Line(terms) => {
                    is_line_match |= terms.iter().all(|term| lowercase.contains(term));
                }
                Predicate::Regex(pattern) => {
                    match super::regex::is_match(pattern, line, work) {
                        Ok(found) => is_line_match |= found,
                        Err(_) => return Err(MatchError::RegexWork),
                    }
                }
                Predicate::Task { is_done } => {
                    is_line_match |= crate::editing::tasks::state(line) == Some(*is_done);
                }
                Predicate::Not(_) | Predicate::Tag(_) | Predicate::Path(_) | Predicate::File(_) => {
                }
            }
        }
        if is_line_match {
            return Ok(true);
        }
    }
    Ok(false)
}

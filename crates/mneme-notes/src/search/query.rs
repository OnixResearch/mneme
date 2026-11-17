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
    parsed.clauses.iter().flatten().any(
        |predicate| matches!(predicate, Predicate::Text(term) if entry.lower_title.contains(term)),
    )
}

pub(super) fn path_matches(entry: &crate::vault::Entry, parsed: &Parsed) -> bool {
    parsed
        .clauses
        .iter()
        .flatten()
        .any(|predicate| match predicate {
            Predicate::Text(term) => entry.lower_path.contains(term),
            Predicate::Path(path) => entry.lower_path.contains(path),
            Predicate::File(file) => entry
                .lower_path
                .rsplit('/')
                .next()
                .is_some_and(|name| name.contains(file)),
            Predicate::Not(_)
            | Predicate::Tag(_)
            | Predicate::Task { .. }
            | Predicate::Line(_)
            | Predicate::Regex(_) => false,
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
    let token_count = tokens.len();
    let mut clauses = Vec::with_capacity(4);
    let mut current = Vec::with_capacity(token_count);
    let mut line_terms: Option<Vec<String>> = None;
    let mut atom_count = 0_usize;
    for token in tokens {
        match token {
            Token::Or => {
                (current, atom_count) = flush_line(line_terms.take(), current, atom_count)?;
                if current.is_empty() {
                    return Err(syntax("OR needs a term on both sides"));
                }
                clauses.push(current);
                current = Vec::with_capacity(token_count);
            }
            Token::Field(field, value, is_negated) if field == "line" => {
                (current, atom_count) = flush_line(line_terms.take(), current, atom_count)?;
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
                    (current, atom_count) =
                        push(current, negate(predicate, is_negated), atom_count)?;
                }
            }
            Token::Field(field, value, is_negated) => {
                (current, atom_count) = flush_line(line_terms.take(), current, atom_count)?;
                if is_negated {
                    return Err(syntax("field operators cannot be negated"));
                }
                let predicate = field_predicate(&field, &value)?;
                (current, atom_count) = push(current, predicate, atom_count)?;
            }
            Token::Regex(pattern) => {
                (current, atom_count) = flush_line(line_terms.take(), current, atom_count)?;
                let compiled = super::regex::parse(&pattern).map_err(syntax)?;
                (current, atom_count) = push(current, Predicate::Regex(compiled), atom_count)?;
            }
        }
    }
    current = flush_line(line_terms.take(), current, atom_count)?.0;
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
    mut predicates: Vec<Predicate>,
    predicate: Predicate,
    atom_count: usize,
) -> Result<(Vec<Predicate>, usize), super::Refusal> {
    let atom_count = atom_count.saturating_add(1);
    if atom_count > QUERY_ATOM_LIMIT {
        return Err(syntax(format!("query exceeds {QUERY_ATOM_LIMIT} terms")));
    }
    predicates.push(predicate);
    Ok((predicates, atom_count))
}

fn negate(predicate: Predicate, is_negated: bool) -> Predicate {
    if is_negated {
        Predicate::Not(Box::new(predicate))
    } else {
        predicate
    }
}

fn flush_line(
    terms: Option<Vec<String>>,
    predicates: Vec<Predicate>,
    atom_count: usize,
) -> Result<(Vec<Predicate>, usize), super::Refusal> {
    let Some(terms) = terms else {
        return Ok((predicates, atom_count));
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
        position = skip_space(&characters, position);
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
        let (token, next) = match characters.get(position) {
            Some('"') => {
                let (phrase, next) = read_quoted(&characters, position)?;
                (Token::Phrase(phrase, is_negated), next)
            }
            Some('/') => {
                if is_negated {
                    return Err(syntax("regular expressions cannot be negated"));
                }
                let (pattern, next) = read_regex(&characters, position)?;
                (Token::Regex(pattern), next)
            }
            Some(_) => read_word(&characters, position, is_negated)?,
            None => return Err(syntax("query ended unexpectedly")),
        };
        tokens.push(token);
        position = next;
    }
    if tokens.is_empty() {
        return Err(super::Refusal::Empty);
    }
    Ok(tokens)
}

fn skip_space(characters: &[char], mut position: usize) -> usize {
    while characters
        .get(position)
        .is_some_and(|character| character.is_whitespace())
    {
        position = position.saturating_add(1);
    }
    position
}

fn read_quoted(characters: &[char], position: usize) -> Result<(String, usize), super::Refusal> {
    let mut position = position.saturating_add(1);
    let mut phrase = String::new();
    while let Some(character) = characters.get(position).copied() {
        position = position.saturating_add(1);
        match character {
            '"' if phrase.is_empty() => return Err(syntax("quoted phrase must not be empty")),
            '"' => return Ok((phrase, position)),
            '\\' => {
                let (escaped, next) = read_quote_escape(characters, position)?;
                phrase.push(escaped);
                position = next;
            }
            other => phrase.push(other),
        }
    }
    Err(syntax("quoted phrase is not closed"))
}

fn read_quote_escape(
    characters: &[char],
    position: usize,
) -> Result<(char, usize), super::Refusal> {
    let escaped = characters
        .get(position)
        .copied()
        .ok_or_else(|| syntax("quoted phrase ends with an escape"))?;
    match escaped {
        '"' | '\\' => Ok((escaped, position.saturating_add(1))),
        _ => Err(syntax("quoted phrases only escape quotes and backslashes")),
    }
}

fn read_regex(characters: &[char], position: usize) -> Result<(String, usize), super::Refusal> {
    let mut position = position.saturating_add(1);
    let mut pattern = String::new();
    while let Some(character) = characters.get(position).copied() {
        position = position.saturating_add(1);
        match character {
            '/' => return Ok((pattern, position)),
            '\\' => {
                pattern.push(character);
                let escaped = characters
                    .get(position)
                    .copied()
                    .ok_or_else(|| syntax("regular expression ends with an escape"))?;
                pattern.push(escaped);
                position = position.saturating_add(1);
            }
            other => pattern.push(other),
        }
    }
    Err(syntax("regular expression must end with /"))
}

fn read_word(
    characters: &[char],
    position: usize,
    is_negated: bool,
) -> Result<(Token, usize), super::Refusal> {
    let mut name = String::new();
    let mut position = position;
    while let Some(character) = characters.get(position).copied() {
        if character.is_whitespace() || character == ':' {
            break;
        }
        name.push(character);
        position = position.saturating_add(1);
    }
    if characters.get(position) == Some(&':') {
        return read_field(characters, position, name, is_negated);
    }
    if name.is_empty() {
        return Err(syntax("query term is empty"));
    }
    if name == "OR" && !is_negated {
        return Ok((Token::Or, position));
    }
    Ok((Token::Word(name, is_negated), position))
}

fn read_field(
    characters: &[char],
    position: usize,
    name: String,
    is_negated: bool,
) -> Result<(Token, usize), super::Refusal> {
    let position = position.saturating_add(1);
    let (value, position) = if characters.get(position) == Some(&'"') {
        read_quoted(characters, position)?
    } else {
        let mut value = String::new();
        let mut position = position;
        while let Some(character) = characters.get(position).copied() {
            if character.is_whitespace() {
                break;
            }
            value.push(character);
            position = position.saturating_add(1);
        }
        (value, position)
    };
    let token = match name.as_str() {
        "tag" | "path" | "file" | "line" | "task" => Token::Field(name, value, is_negated),
        _ => Token::Word(format!("{name}:{value}"), is_negated),
    };
    Ok((token, position))
}

/// Whether every clause is false, one is true, or some source was unavailable.
pub(super) fn matches_entry(
    entry: &crate::vault::Entry,
    parsed: &Parsed,
    mut work: usize,
) -> Result<(bool, usize), (MatchError, usize)> {
    let mut unknown = None;
    for clause in &parsed.clauses {
        match matches_clause(entry, clause, work) {
            Ok((true, next_work)) => return Ok((true, next_work)),
            Ok((false, next_work)) => work = next_work,
            Err((error, next_work)) => {
                work = next_work;
                unknown = unknown.or(Some(error));
            }
        }
    }
    match unknown {
        Some(error) => Err((error, work)),
        None => Ok((false, work)),
    }
}

fn matches_clause(
    entry: &crate::vault::Entry,
    clause: &[Predicate],
    mut work: usize,
) -> Result<(bool, usize), (MatchError, usize)> {
    let mut unknown = None;
    for predicate in clause {
        match matches_predicate(entry, predicate, work) {
            Ok((true, next_work)) => work = next_work,
            Ok((false, next_work)) => return Ok((false, next_work)),
            Err((error, next_work)) => {
                work = next_work;
                unknown = unknown.or(Some(error));
            }
        }
    }
    match unknown {
        Some(error) => Err((error, work)),
        None => Ok((true, work)),
    }
}

fn matches_predicate(
    entry: &crate::vault::Entry,
    predicate: &Predicate,
    work: usize,
) -> Result<(bool, usize), (MatchError, usize)> {
    match predicate {
        Predicate::Text(term) => text_matches(entry, term)
            .map(|is_match| (is_match, work))
            .map_err(|error| (error, work)),
        Predicate::Not(inner) => match inner.as_ref() {
            Predicate::Text(term) => text_matches(entry, term)
                .map(|is_match| (!is_match, work))
                .map_err(|error| (error, work)),
            Predicate::Not(_)
            | Predicate::Tag(_)
            | Predicate::Path(_)
            | Predicate::File(_)
            | Predicate::Task { .. }
            | Predicate::Line(_)
            | Predicate::Regex(_) => Ok((false, work)),
        },
        Predicate::Tag(tag) => {
            require_source(entry).map_err(|error| (error, work))?;
            Ok((entry.tags.iter().any(|candidate| candidate == tag), work))
        }
        Predicate::Path(path) => Ok((entry.lower_path.contains(path), work)),
        Predicate::File(file) => Ok((file_matches(entry, file), work)),
        Predicate::Task { is_done } => task_matches(entry, *is_done)
            .map(|is_match| (is_match, work))
            .map_err(|error| (error, work)),
        Predicate::Line(terms) => line_group_matches(entry, terms)
            .map(|is_match| (is_match, work))
            .map_err(|error| (error, work)),
        Predicate::Regex(pattern) => regex_matches(entry, pattern, work),
    }
}

fn text_matches(entry: &crate::vault::Entry, term: &str) -> Result<bool, MatchError> {
    if entry.lower_title.contains(term)
        || entry.lower_path.contains(term)
        || recognized_lower(entry).any(|lower| lower.contains(term))
    {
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

fn line_group_matches(entry: &crate::vault::Entry, terms: &[String]) -> Result<bool, MatchError> {
    let is_recognized_match = recognized_lower(entry)
        .flat_map(str::lines)
        .any(|lowercase| terms.iter().all(|term| lowercase.contains(term)));
    if is_recognized_match {
        return Ok(true);
    }
    let (source, lower) = body(entry)?;
    Ok(source
        .lines()
        .zip(lower.lines())
        .any(|(_, lowercase)| terms.iter().all(|term| lowercase.contains(term))))
}

fn regex_matches(
    entry: &crate::vault::Entry,
    pattern: &super::regex::Pattern,
    mut work: usize,
) -> Result<(bool, usize), (MatchError, usize)> {
    for line in recognized_content(entry).flat_map(str::lines) {
        match super::regex::is_match(pattern, line, work) {
            Ok((true, next_work)) => return Ok((true, next_work)),
            Ok((false, next_work)) => work = next_work,
            Err((_, next_work)) => return Err((MatchError::RegexWork, next_work)),
        }
    }
    let (source, _) = body(entry).map_err(|error| (error, work))?;
    for line in source.lines() {
        match super::regex::is_match(pattern, line, work) {
            Ok((true, next_work)) => return Ok((true, next_work)),
            Ok((false, next_work)) => work = next_work,
            Err((_, next_work)) => return Err((MatchError::RegexWork, next_work)),
        }
    }
    Ok((false, work))
}

/// Lowercase copies of the note's searchable recognized texts.
fn recognized_lower(entry: &crate::vault::Entry) -> impl Iterator<Item = &str> {
    entry
        .recognized
        .iter()
        .filter_map(|recognized| recognized.lower.as_deref().ok())
}

/// The note's searchable recognized texts as recognized.
fn recognized_content(entry: &crate::vault::Entry) -> impl Iterator<Item = &str> {
    entry
        .recognized
        .iter()
        .filter(|recognized| recognized.lower.is_ok())
        .filter_map(|recognized| match &recognized.text.content {
            crate::ports::NoteText::Text(content) => Some(content.as_str()),
            crate::ports::NoteText::Unavailable(_) => None,
        })
}

fn body(entry: &crate::vault::Entry) -> Result<(&str, &str), MatchError> {
    match &entry.body {
        crate::vault::Body::Indexed { text, lower, .. } => Ok((text, lower)),
        crate::vault::Body::Skipped(reason) => Err(MatchError::Source(reason.clone())),
    }
}

pub(super) fn line_filters(entry: &crate::vault::Entry, parsed: &Parsed) -> Vec<bool> {
    parsed
        .clauses
        .iter()
        .map(|clause| {
            clause.iter().all(|predicate| match predicate {
                Predicate::Text(_) | Predicate::Line(_) | Predicate::Regex(_) => true,
                Predicate::Not(_)
                | Predicate::Tag(_)
                | Predicate::Path(_)
                | Predicate::File(_)
                | Predicate::Task { .. } => {
                    matches_predicate(entry, predicate, 0).is_ok_and(|(is_match, _)| is_match)
                }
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
    mut work: usize,
) -> Result<(bool, usize), (MatchError, usize)> {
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
                Predicate::Regex(pattern) => match super::regex::is_match(pattern, line, work) {
                    Ok((found, next_work)) => {
                        is_line_match |= found;
                        work = next_work;
                    }
                    Err((_, next_work)) => {
                        return Err((MatchError::RegexWork, next_work));
                    }
                },
                Predicate::Task { is_done } => {
                    is_line_match |= crate::editing::tasks::state(line) == Some(*is_done);
                }
                Predicate::Not(_) | Predicate::Tag(_) | Predicate::Path(_) | Predicate::File(_) => {
                }
            }
        }
        if is_line_match {
            return Ok((true, work));
        }
    }
    Ok((false, work))
}

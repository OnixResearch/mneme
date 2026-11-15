/// Maximum automaton state checks for all regular-expression search in one report.
pub(super) const WORK_LIMIT: usize = 8_000_000;
const PATTERN_CHARACTER_LIMIT: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct WorkLimit;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Pattern {
    atoms: Vec<Atom>,
    is_anchored_start: bool,
    is_anchored_end: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Atom {
    matcher: Matcher,
    quantifier: Quantifier,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Matcher {
    Literal(char),
    Any,
    Class {
        is_negated: bool,
        ranges: Vec<(char, char)>,
    },
    Digit,
    Word,
    Space,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Quantifier {
    One,
    ZeroOrMore,
    OneOrMore,
    ZeroOrOne,
}

/// Compile the documented bounded expression subset.
pub(super) fn parse(source: &str) -> Result<Pattern, String> {
    let characters: Vec<char> = source.chars().collect();
    if characters.len() > PATTERN_CHARACTER_LIMIT {
        return Err(format!(
            "regular expression exceeds {PATTERN_CHARACTER_LIMIT} characters"
        ));
    }
    let mut position = 0;
    let mut end = characters.len();
    let is_anchored_start = characters.first() == Some(&'^');
    if is_anchored_start {
        position = 1;
    }
    let is_anchored_end = end > position && characters.get(end.saturating_sub(1)) == Some(&'$');
    if is_anchored_end {
        end = end.saturating_sub(1);
    }
    let mut atoms = Vec::with_capacity(end.saturating_sub(position));
    while position < end {
        let matcher = parse_atom(&characters, &mut position, end)?;
        let quantifier = parse_quantifier(&characters, &mut position, end)?;
        atoms.push(Atom {
            matcher,
            quantifier,
        });
    }
    if atoms.is_empty() {
        return Err("regular expression must match at least one character".to_owned());
    }
    Ok(Pattern {
        atoms,
        is_anchored_start,
        is_anchored_end,
    })
}

fn parse_atom(
    characters: &[char],
    position: &mut usize,
    end: usize,
) -> Result<Matcher, String> {
    let character = characters
        .get(*position)
        .copied()
        .ok_or_else(|| "regular expression ended before an atom".to_owned())?;
    *position = position.saturating_add(1);
    match character {
        '.' => Ok(Matcher::Any),
        '[' => parse_class(characters, position, end),
        '\\' => parse_escape(characters, position, end),
        '*' | '+' | '?' => Err(format!("quantifier {character} has no preceding atom")),
        '^' | '$' => Err(format!("anchor {character} is only valid at an edge")),
        '(' | ')' | '|' | '{' | '}' => Err(format!(
            "regular-expression operator {character} is outside the supported subset"
        )),
        ']' => Err("unmatched ] in regular expression".to_owned()),
        other => Ok(Matcher::Literal(other)),
    }
}

fn parse_escape(characters: &[char], position: &mut usize, end: usize) -> Result<Matcher, String> {
    let escaped = characters
        .get(*position)
        .copied()
        .filter(|_| *position < end)
        .ok_or_else(|| "regular expression ends with an escape".to_owned())?;
    *position = position.saturating_add(1);
    match escaped {
        'd' => Ok(Matcher::Digit),
        'w' => Ok(Matcher::Word),
        's' => Ok(Matcher::Space),
        other => Ok(Matcher::Literal(other)),
    }
}

fn parse_class(
    characters: &[char],
    position: &mut usize,
    end: usize,
) -> Result<Matcher, String> {
    let is_negated = characters.get(*position) == Some(&'^');
    if is_negated {
        *position = position.saturating_add(1);
    }
    let mut ranges = Vec::with_capacity(8);
    while *position < end && characters.get(*position) != Some(&']') {
        let first = class_character(characters, position, end)?;
        if position.saturating_add(1) < end
            && characters.get(*position) == Some(&'-')
            && characters.get(position.saturating_add(1)) != Some(&']')
        {
            *position = position.saturating_add(1);
            let last = class_character(characters, position, end)?;
            if first > last {
                return Err("character-class range is reversed".to_owned());
            }
            ranges.push((first, last));
        } else {
            ranges.push((first, first));
        }
    }
    if ranges.is_empty() {
        return Err("character class must not be empty".to_owned());
    }
    if characters.get(*position) != Some(&']') {
        return Err("character class is not closed".to_owned());
    }
    *position = position.saturating_add(1);
    Ok(Matcher::Class { is_negated, ranges })
}

fn class_character(characters: &[char], position: &mut usize, end: usize) -> Result<char, String> {
    let character = characters
        .get(*position)
        .copied()
        .filter(|_| *position < end)
        .ok_or_else(|| "character class is not closed".to_owned())?;
    *position = position.saturating_add(1);
    if character != '\\' {
        return Ok(character);
    }
    let escaped = characters
        .get(*position)
        .copied()
        .filter(|_| *position < end)
        .ok_or_else(|| "character class ends with an escape".to_owned())?;
    *position = position.saturating_add(1);
    Ok(escaped)
}

fn parse_quantifier(
    characters: &[char],
    position: &mut usize,
    end: usize,
) -> Result<Quantifier, String> {
    let quantifier = match characters.get(*position).copied() {
        Some('*') => Some(Quantifier::ZeroOrMore),
        Some('+') => Some(Quantifier::OneOrMore),
        Some('?') => Some(Quantifier::ZeroOrOne),
        Some(_) | None => None,
    };
    let Some(quantifier) = quantifier else {
        return Ok(Quantifier::One);
    };
    *position = position.saturating_add(1);
    if *position < end && characters.get(*position).is_some_and(|item| matches!(item, '*' | '+' | '?')) {
        return Err("a regular-expression atom has more than one quantifier".to_owned());
    }
    Ok(quantifier)
}

/// Whether `text` contains a match, or the shared work bound was reached.
pub(super) fn is_match(
    pattern: &Pattern,
    text: &str,
    work: &mut usize,
) -> Result<bool, WorkLimit> {
    let final_state = 1_u128 << pattern.atoms.len();
    let mut states = if pattern.is_anchored_start { 0 } else { 1 };
    states = epsilon_closure(pattern, states);
    if !pattern.is_anchored_end && states & final_state != 0 {
        return Ok(true);
    }
    for (position, character) in text.chars().enumerate() {
        if !pattern.is_anchored_start || position == 0 {
            states |= 1;
        }
        states = epsilon_closure(pattern, states);
        let mut next = 0_u128;
        for (index, atom) in pattern.atoms.iter().enumerate() {
            if *work >= WORK_LIMIT {
                return Err(WorkLimit);
            }
            *work = work.saturating_add(1);
            if states & (1_u128 << index) == 0 {
                continue;
            }
            if atom.matches(character) {
                next |= match atom.quantifier {
                    Quantifier::One | Quantifier::ZeroOrOne => 1_u128 << index.saturating_add(1),
                    Quantifier::ZeroOrMore | Quantifier::OneOrMore => {
                        (1_u128 << index) | (1_u128 << index.saturating_add(1))
                    }
                };
            }
        }
        states = epsilon_closure(pattern, next);
        if !pattern.is_anchored_end && states & final_state != 0 {
            return Ok(true);
        }
    }
    if !pattern.is_anchored_start {
        states |= 1;
    }
    states = epsilon_closure(pattern, states);
    Ok(states & final_state != 0)
}

fn epsilon_closure(pattern: &Pattern, mut states: u128) -> u128 {
    for (index, atom) in pattern.atoms.iter().enumerate() {
        let is_optional = matches!(
            atom.quantifier,
            Quantifier::ZeroOrMore | Quantifier::ZeroOrOne
        );
        if is_optional && states & (1_u128 << index) != 0 {
            states |= 1_u128 << index.saturating_add(1);
        }
    }
    states
}

impl Atom {
    fn matches(&self, character: char) -> bool {
        match &self.matcher {
            Matcher::Literal(expected) => character.eq_ignore_ascii_case(expected),
            Matcher::Any => true,
            Matcher::Class { is_negated, ranges } => {
                let is_in_class = ranges.iter().any(|(first, last)| {
                    let lower = character.to_ascii_lowercase();
                    let upper = character.to_ascii_uppercase();
                    (*first <= lower && lower <= *last) || (*first <= upper && upper <= *last)
                });
                is_in_class != *is_negated
            }
            Matcher::Digit => character.is_ascii_digit(),
            Matcher::Word => character.is_alphanumeric() || character == '_',
            Matcher::Space => character.is_whitespace(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_patterns_match_literals_classes_anchors_and_quantifiers() {
        for (pattern, text) in [
            ("^quick.*fox$", "Quick brown fox"),
            ("colou?r", "colour"),
            ("[a-z]+\\d", "item7"),
            ("foo|bar", "bar"),
        ] {
            if pattern == "foo|bar" {
                assert!(parse(pattern).is_err());
                continue;
            }
            let pattern = parse(pattern).expect("pattern");
            let mut work = 0_usize;
            assert!(is_match(&pattern, text, &mut work).expect("bounded match"));
        }
    }

    #[test]
    fn unsupported_or_malformed_patterns_are_refused() {
        for pattern in ["", "[z-a]", "(foo)", "a**", "foo$bar"] {
            assert!(parse(pattern).is_err(), "{pattern:?}");
        }
    }
}

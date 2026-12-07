//! The pure logic behind editing a note's source.
//!
//! Positions are [`Caret`]s: a zero-based line and a byte offset within that
//! line, the coordinates the desktop's text editor reports. Lines are split on
//! `\n`, and a trailing `\r` belongs to the line ending, not to its text.

pub mod autosave;
pub mod completion;
pub mod find;
pub mod highlight;
pub mod outline;
pub mod tasks;
pub mod undo;

/// A position in a source: a zero-based line and a byte offset in that line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Caret {
    pub line: usize,
    /// Byte offset within the line, on a character boundary.
    pub column: usize,
}

/// The text of every line of `source`, without line endings.
pub fn lines(source: &str) -> impl Iterator<Item = &str> {
    source
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
}

/// A bounded, UTF-8 Hunspell dictionary with the short-flag PFX/SFX profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dictionary {
    words: std::collections::BTreeSet<String>,
}

/// Maximum accepted bytes in the Hunspell files.
pub const SPELLING_FILE_LIMIT: usize = 4 * 1024 * 1024;
/// Maximum dictionary entries accepted from one `.dic` file.
pub const SPELLING_WORD_LIMIT: usize = 50_000;
/// Maximum short-flag affix rules accepted from one `.aff` file.
pub const SPELLING_RULE_LIMIT: usize = 128;
/// Maximum UTF-8 bytes in a word considered by the spell checker.
pub const SPELLING_WORD_BYTES: usize = 64;
/// Maximum spellings saved in one vault's user dictionary.
pub const SPELLING_USER_WORD_LIMIT: usize = 2_048;
/// Maximum expanded words retained from one dictionary.
pub const SPELLING_EXPANSION_LIMIT: usize = 100_000;
const SPELLING_CROSS_PRODUCT_LIMIT: usize = 100_000;
const SPELLING_WORDS_PER_LINE_LIMIT: usize = 2_048;

#[derive(Clone, Debug, PartialEq, Eq)]
struct AffixRule {
    is_prefix: bool,
    flag: char,
    is_cross: bool,
    strip: String,
    add: String,
    condition: Vec<ConditionPart>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ConditionPart {
    Any,
    Literal(char),
    CharacterSet {
        is_negated: bool,
        characters: Vec<char>,
        ranges: Vec<(char, char)>,
    },
}

impl Dictionary {
    /// Parse UTF-8 Hunspell files using short flags and simple PFX/SFX rules.
    ///
    /// Supported conditions are `.`, literals, and positive or negated
    /// character classes with optional ASCII ranges. Continuation classes,
    /// complex flags, aliases, compound rules and legacy encodings are refused.
    pub fn parse_hunspell(affix: &str, dictionary: &str) -> Result<Dictionary, String> {
        if affix.len() > SPELLING_FILE_LIMIT || dictionary.len() > SPELLING_FILE_LIMIT {
            return Err("Hunspell file exceeds the 4 MiB limit".to_owned());
        }
        let rules = parse_affix_rules(affix)?;
        let mut lines = dictionary.lines();
        let count = lines
            .next()
            .unwrap_or_default()
            .trim_start_matches('\u{feff}')
            .trim()
            .parse::<usize>()
            .map_err(|_| "Hunspell dictionary has no entry count".to_owned())?;
        if count > SPELLING_WORD_LIMIT {
            return Err("Hunspell dictionary exceeds the 50,000 entry limit".to_owned());
        }
        let mut rules_by_flag: [Vec<&AffixRule>; 128] = std::array::from_fn(|_| Vec::new());
        for rule in &rules {
            let Some(group) = rules_by_flag.get_mut(rule.flag as usize) else {
                return Err("Hunspell flags must use the short ASCII profile".to_owned());
            };
            group.push(rule);
        }
        let mut words = std::collections::BTreeSet::new();
        let mut cross_products = 0usize;
        for line in lines.take(count) {
            let entry = line.split_whitespace().next().unwrap_or_default();
            if entry.is_empty() || entry.starts_with('#') {
                continue;
            }
            let (root, flags) = entry.split_once('/').unwrap_or((entry, ""));
            if root.len() > SPELLING_WORD_BYTES {
                continue;
            }
            if !flags.is_ascii() {
                return Err("Hunspell flags must use the short ASCII profile".to_owned());
            }
            let root = root.to_lowercase();
            (words, cross_products) =
                expand_hunspell_entry(words, &root, flags, &rules_by_flag, cross_products)?;
        }
        Ok(Dictionary { words })
    }

    /// Whether `word` is in the dictionary or the per-vault user word list.
    pub fn is_correct(&self, word: &str, user_words: &[String]) -> bool {
        if word.is_empty() || word.len() > SPELLING_WORD_BYTES {
            return true;
        }
        let has_uppercase = word.chars().any(char::is_uppercase);
        let is_in_dictionary = if has_uppercase {
            self.words.contains(&word.to_lowercase())
        } else {
            self.words.contains(word)
        };
        is_in_dictionary
            || user_words
                .iter()
                .take(SPELLING_USER_WORD_LIMIT)
                .any(|candidate| is_same_case_insensitive(candidate, word))
    }

    /// Add at most the bounded number of plain UTF-8 words to a copy.
    pub fn with_user_words(self, words: &str) -> Dictionary {
        let mut dictionary = self;
        for word in words.split_whitespace().take(SPELLING_USER_WORD_LIMIT) {
            if !word.is_empty()
                && word.len() <= SPELLING_WORD_BYTES
                && dictionary.words.len() < SPELLING_EXPANSION_LIMIT + SPELLING_USER_WORD_LIMIT
            {
                dictionary.words.insert(word.to_lowercase());
            }
        }
        dictionary
    }

    /// Return the closest spellings within edit distance two, in stable order.
    #[allow(unknown_lints, usize_in_public_api)] // the caller supplies a bounded suggestion count
    pub fn suggestions(&self, word: &str, limit: usize) -> Vec<String> {
        if word.is_empty() || word.len() > SPELLING_WORD_BYTES || limit == 0 {
            return Vec::new();
        }
        let word = word.to_lowercase();
        let limit = limit.min(8);
        let mut ranked = Vec::with_capacity(limit.min(8));
        for candidate in &self.words {
            let Some(distance) = spelling_distance(&word, candidate) else {
                continue;
            };
            if distance > 2 {
                continue;
            }
            let position = ranked
                .iter()
                .position(|(rank, value): &(usize, String)| {
                    distance < *rank || (distance == *rank && candidate < value)
                })
                .unwrap_or(ranked.len());
            if position < limit {
                ranked.insert(position, (distance, candidate.clone()));
                if ranked.len() > limit {
                    ranked.pop();
                }
            }
        }
        ranked.into_iter().map(|(_, word)| word).collect()
    }
}

fn expand_hunspell_entry(
    words: std::collections::BTreeSet<String>,
    root: &str,
    flags: &str,
    rules_by_flag: &[Vec<&AffixRule>; 128],
    cross_products: usize,
) -> Result<(std::collections::BTreeSet<String>, usize), String> {
    let mut words = insert_spelling(words, root)?;
    let flags: Vec<char> = flags.chars().collect();
    for flag in &flags {
        let Some(group) = rules_by_flag.get(*flag as usize) else {
            return Err("Hunspell flags must use the short ASCII profile".to_owned());
        };
        for rule in group {
            if let Some(expanded) = apply_affix(root, rule) {
                words = insert_spelling(words, &expanded)?;
            }
        }
    }
    let mut cross_products = cross_products;
    for prefix_flag in &flags {
        let Some(prefix_group) = rules_by_flag.get(*prefix_flag as usize) else {
            return Err("Hunspell flags must use the short ASCII profile".to_owned());
        };
        for prefix in prefix_group
            .iter()
            .filter(|rule| rule.is_prefix && rule.is_cross)
        {
            let Some(prefixed) = apply_affix(root, prefix) else {
                continue;
            };
            for suffix_flag in &flags {
                let Some(suffix_group) = rules_by_flag.get(*suffix_flag as usize) else {
                    return Err("Hunspell flags must use the short ASCII profile".to_owned());
                };
                for suffix in suffix_group
                    .iter()
                    .filter(|rule| !rule.is_prefix && rule.is_cross)
                {
                    cross_products = cross_products.saturating_add(1);
                    if cross_products > SPELLING_CROSS_PRODUCT_LIMIT {
                        return Err(
                            "Hunspell cross products exceed the 100,000 rule limit".to_owned()
                        );
                    }
                    if let Some(expanded) = apply_affix(&prefixed, suffix) {
                        words = insert_spelling(words, &expanded)?;
                    }
                }
            }
        }
    }
    Ok((words, cross_products))
}

fn insert_spelling(
    words: std::collections::BTreeSet<String>,
    word: &str,
) -> Result<std::collections::BTreeSet<String>, String> {
    if word.is_empty() || word.len() > SPELLING_WORD_BYTES || words.contains(word) {
        return Ok(words);
    }
    if words.len() >= SPELLING_EXPANSION_LIMIT {
        return Err("Hunspell expansions exceed the 100,000 spelling limit".to_owned());
    }
    let mut words = words;
    words.insert(word.to_owned());
    Ok(words)
}

fn is_same_case_insensitive(left: &str, right: &str) -> bool {
    left.chars()
        .flat_map(char::to_lowercase)
        .eq(right.chars().flat_map(char::to_lowercase))
}

fn parse_affix_rules(affix: &str) -> Result<Vec<AffixRule>, String> {
    let lines: Vec<&str> = affix.lines().collect();
    let mut rules = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let fields: Vec<&str> = lines[index].split_whitespace().collect();
        if fields.first() == Some(&"FLAG")
            && fields
                .get(1)
                .is_some_and(|style| !style.eq_ignore_ascii_case("short"))
        {
            return Err("Hunspell flags must use the short profile".to_owned());
        }
        if fields.first().is_some_and(|field| *field == "SET")
            && fields
                .get(1)
                .is_some_and(|encoding| !encoding.eq_ignore_ascii_case("UTF-8"))
        {
            return Err("Hunspell encoding must be UTF-8".to_owned());
        }
        let is_prefix = fields.first() == Some(&"PFX");
        let is_suffix = fields.first() == Some(&"SFX");
        if !is_prefix && !is_suffix {
            index = index.saturating_add(1);
            continue;
        }
        let Some((flag, is_cross, count)) = affix_header(&fields) else {
            return Err(format!(
                "invalid Hunspell affix header on line {}",
                index + 1
            ));
        };
        let group_end = index
            .checked_add(count)
            .and_then(|end| end.checked_add(1))
            .filter(|end| *end <= lines.len())
            .ok_or_else(|| "Hunspell affix group is incomplete".to_owned())?;
        for rule_line in &lines[index + 1..group_end] {
            let fields: Vec<&str> = rule_line.split_whitespace().collect();
            let kind = if is_prefix { "PFX" } else { "SFX" };
            if fields.len() < 5 || fields[0] != kind || fields[1] != flag {
                return Err("Hunspell affix rule does not match its header".to_owned());
            }
            if rules.len() >= SPELLING_RULE_LIMIT {
                return Err("Hunspell affix rules exceed the 128 rule limit".to_owned());
            }
            let strip = hunspell_text(fields[2]);
            let add = hunspell_text(fields[3].split('/').next().unwrap_or_default());
            let condition = parse_condition(fields[4])?;
            rules.push(AffixRule {
                is_prefix,
                flag: flag.chars().next().unwrap_or_default(),
                is_cross,
                strip,
                add,
                condition,
            });
        }
        index = group_end;
    }
    Ok(rules)
}

fn affix_header<'a>(fields: &[&'a str]) -> Option<(&'a str, bool, usize)> {
    if fields.len() != 4 || fields[1].chars().count() != 1 {
        return None;
    }
    let is_cross = match fields[2] {
        "Y" => true,
        "N" => false,
        _ => return None,
    };
    let count = fields[3].parse::<usize>().ok()?;
    (count <= SPELLING_RULE_LIMIT).then_some((fields[1], is_cross, count))
}

fn hunspell_text(value: &str) -> String {
    if value == "0" {
        String::new()
    } else {
        value.to_owned()
    }
}

fn parse_condition(value: &str) -> Result<Vec<ConditionPart>, String> {
    let mut parts = Vec::with_capacity(value.len().min(SPELLING_WORD_BYTES));
    let mut chars = value.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '.' => {
                if parts.len() >= SPELLING_WORD_BYTES {
                    return Err("Hunspell affix condition exceeds the word limit".to_owned());
                }
                parts.push(ConditionPart::Any);
            }
            '[' => {
                let is_negated = chars.peek() == Some(&'^');
                if is_negated {
                    chars.next();
                }
                let mut contents = Vec::with_capacity(value.len().min(SPELLING_WORD_BYTES));
                let mut is_closed = false;
                for value in chars.by_ref() {
                    if value == ']' {
                        is_closed = true;
                        break;
                    }
                    if contents.len() >= SPELLING_WORD_BYTES {
                        return Err("Hunspell affix condition exceeds the word limit".to_owned());
                    }
                    contents.push(value);
                }
                if !is_closed || contents.is_empty() {
                    return Err("invalid Hunspell character class".to_owned());
                }
                let mut characters = Vec::with_capacity(contents.len());
                let mut ranges = Vec::with_capacity(contents.len());
                let mut index = 0;
                while index < contents.len() {
                    if index + 2 < contents.len() && contents[index + 1] == '-' {
                        ranges.push((contents[index], contents[index + 2]));
                        index += 3;
                    } else {
                        characters.push(contents[index]);
                        index += 1;
                    }
                }
                if parts.len() >= SPELLING_WORD_BYTES {
                    return Err("Hunspell affix condition exceeds the word limit".to_owned());
                }
                parts.push(ConditionPart::CharacterSet {
                    is_negated,
                    characters,
                    ranges,
                });
            }
            _ => {
                if parts.len() >= SPELLING_WORD_BYTES {
                    return Err("Hunspell affix condition exceeds the word limit".to_owned());
                }
                parts.push(ConditionPart::Literal(character));
            }
        }
    }
    if parts.len() > SPELLING_WORD_BYTES {
        return Err("Hunspell affix condition exceeds the word limit".to_owned());
    }
    Ok(parts)
}

fn apply_affix(word: &str, rule: &AffixRule) -> Option<String> {
    let characters: Vec<char> = word.chars().collect();
    if characters.len() < rule.condition.len() || !is_condition_matching(&characters, rule) {
        return None;
    }
    let stem = if rule.is_prefix {
        word.strip_prefix(&rule.strip)?
    } else {
        word.strip_suffix(&rule.strip)?
    };
    let expanded = if rule.is_prefix {
        format!("{}{stem}", rule.add)
    } else {
        format!("{stem}{}", rule.add)
    };
    (expanded.len() <= SPELLING_WORD_BYTES).then_some(expanded)
}

fn is_condition_matching(characters: &[char], rule: &AffixRule) -> bool {
    rule.condition.iter().enumerate().all(|(index, part)| {
        let position = if rule.is_prefix {
            index
        } else {
            characters
                .len()
                .saturating_sub(rule.condition.len())
                .saturating_add(index)
        };
        characters
            .get(position)
            .is_some_and(|character| is_condition_part_matching(part, *character))
    })
}

fn is_condition_part_matching(part: &ConditionPart, character: char) -> bool {
    match part {
        ConditionPart::Any => true,
        ConditionPart::Literal(expected) => character == *expected,
        ConditionPart::CharacterSet {
            is_negated,
            characters,
            ranges,
        } => {
            let is_in = characters.contains(&character)
                || ranges
                    .iter()
                    .any(|(start, end)| *start <= character && character <= *end);
            is_in != *is_negated
        }
    }
}

fn spelling_distance(left: &str, right: &str) -> Option<usize> {
    if left.len() > SPELLING_WORD_BYTES || right.len() > SPELLING_WORD_BYTES {
        return None;
    }
    let mut left_characters = ['\0'; SPELLING_WORD_BYTES];
    let mut right_characters = ['\0'; SPELLING_WORD_BYTES];
    let mut left_length = 0;
    for character in left.chars() {
        *left_characters.get_mut(left_length)? = character;
        left_length += 1;
    }
    let mut right_length = 0;
    for character in right.chars() {
        *right_characters.get_mut(right_length)? = character;
        right_length += 1;
    }
    if left_length.abs_diff(right_length) > 2 {
        return None;
    }
    let mut previous = [0usize; SPELLING_WORD_BYTES + 1];
    let mut current = [0usize; SPELLING_WORD_BYTES + 1];
    for (index, cell) in previous.iter_mut().take(right_length + 1).enumerate() {
        *cell = index;
    }
    for (left_index, left_character) in left_characters[..left_length].iter().enumerate() {
        current.fill(3);
        current[0] = left_index + 1;
        let first_column = (left_index + 1).saturating_sub(2).max(1);
        let last_column = right_length.min(left_index.saturating_add(3));
        for column in first_column..=last_column {
            let right_index = column - 1;
            let right_character = right_characters[right_index];
            let insertion = current[right_index] + 1;
            let deletion = previous[column] + 1;
            let substitution = previous[right_index]
                + if *left_character == right_character {
                    0
                } else {
                    1
                };
            current[column] = insertion.min(deletion).min(substitution);
        }
        let row_minimum = current
            .iter()
            .take(last_column.saturating_add(1))
            .skip(first_column)
            .copied()
            .min()
            .unwrap_or(3)
            .min(if left_index < 2 { current[0] } else { 3 });
        if row_minimum > 2 {
            return None;
        }
        std::mem::swap(&mut previous, &mut current);
    }
    Some(previous[right_length])
}

/// Highlight misspelled words while preserving markup spans and block state.
pub fn spellcheck_line(
    state: highlight::LineState,
    line: &str,
    dictionary: &Dictionary,
    user_words: &[String],
) -> (Vec<highlight::Span>, highlight::LineState) {
    let (base, next) = highlight::scan(state, line);
    let words = spelling_words(line);
    let mut misspelled = Vec::with_capacity(words.len());
    let urls = url_ranges(line);
    for word in words {
        let is_protected = base.iter().any(|span| {
            span.start < word.end
                && word.start < span.end
                && matches!(
                    span.category,
                    highlight::Category::Link
                        | highlight::Category::Delimiter
                        | highlight::Category::Monospace
                        | highlight::Category::Verbatim
                        | highlight::Category::Comment
                )
        }) || urls
            .iter()
            .any(|url| url.start < word.end && word.start < url.end);
        let text = &line[word.start..word.end];
        if !is_protected && !dictionary.is_correct(text, user_words) {
            misspelled.push(word);
        }
    }
    (overlay_spelling(base, misspelled), next)
}

/// Find a misspelled word at the caret, if one is present.
#[allow(unknown_lints, usize_in_public_api)] // the caret is a byte offset from the text editor
pub fn misspelled_word_at(
    state: highlight::LineState,
    line: &str,
    column: usize,
    dictionary: &Dictionary,
    user_words: &[String],
) -> Option<(std::ops::Range<usize>, String)> {
    let (spans, _) = spellcheck_line(state, line, dictionary, user_words);
    let span = spans.into_iter().find(|span| {
        span.category == highlight::Category::Misspelling
            && span.start <= column
            && column <= span.end
    })?;
    Some((
        span.start..span.end,
        line.get(span.start..span.end)?.to_owned(),
    ))
}

fn spelling_words(line: &str) -> Vec<highlight::Span> {
    let mut words = Vec::with_capacity((line.len() / 2).min(SPELLING_WORDS_PER_LINE_LIMIT));
    let mut cursor = 0;
    while cursor < line.len() {
        if words.len() >= SPELLING_WORDS_PER_LINE_LIMIT {
            break;
        }
        let Some(character) = line[cursor..].chars().next() else {
            break;
        };
        if !character.is_alphabetic() {
            cursor += character.len_utf8();
            continue;
        }
        let start = cursor;
        cursor += character.len_utf8();
        while cursor < line.len() {
            let Some(next) = line[cursor..].chars().next() else {
                break;
            };
            if next.is_alphanumeric()
                || (matches!(next, '\'' | '’')
                    && line[cursor + next.len_utf8()..]
                        .chars()
                        .next()
                        .is_some_and(char::is_alphabetic))
            {
                cursor += next.len_utf8();
            } else {
                break;
            }
        }
        words.push(highlight::Span {
            start,
            end: cursor,
            category: highlight::Category::Misspelling,
        });
    }
    words
}

fn url_ranges(line: &str) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::with_capacity((line.len() / 64).min(SPELLING_WORDS_PER_LINE_LIMIT));
    for (start, _) in line.char_indices() {
        if ranges.len() >= SPELLING_WORDS_PER_LINE_LIMIT {
            break;
        }
        let is_boundary = start == 0
            || line[..start]
                .chars()
                .next_back()
                .is_none_or(|character| !character.is_alphanumeric());
        if !is_boundary || !is_url_start(&line[start..]) {
            continue;
        }
        let end = line[start..]
            .char_indices()
            .find(|(_, character)| {
                character.is_whitespace() || matches!(*character, ')' | ']' | '>' | '"')
            })
            .map_or(line.len(), |(offset, _)| start + offset);
        ranges.push(start..end);
    }
    ranges
}

fn is_url_start(value: &str) -> bool {
    if value.starts_with("www.") || value.starts_with("mailto:") {
        return true;
    }
    let Some((scheme, _)) = value.split_once("://") else {
        return false;
    };
    let mut bytes = scheme.bytes();
    bytes.next().is_some_and(|byte| byte.is_ascii_alphabetic())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
}

fn overlay_spelling(
    base: Vec<highlight::Span>,
    misspelled: Vec<highlight::Span>,
) -> Vec<highlight::Span> {
    let mut boundaries = Vec::with_capacity(base.len().saturating_add(misspelled.len()) * 2);
    for span in base.iter().chain(misspelled.iter()) {
        boundaries.extend([span.start, span.end]);
    }
    boundaries.sort_unstable();
    boundaries.dedup();
    let mut output: Vec<highlight::Span> = Vec::with_capacity(boundaries.len());
    for pair in boundaries.windows(2) {
        let start = pair[0];
        let end = pair[1];
        let is_misspelled = misspelled
            .iter()
            .any(|span| span.start <= start && end <= span.end);
        let category = if is_misspelled {
            Some(highlight::Category::Misspelling)
        } else {
            base.iter()
                .find(|span| span.start <= start && end <= span.end)
                .map(|span| span.category)
        };
        let Some(category) = category else {
            continue;
        };
        if let Some(previous) = output.last_mut()
            && previous.end == start
            && previous.category == category
        {
            previous.end = end;
        } else {
            output.push(highlight::Span {
                start,
                end,
                category,
            });
        }
    }
    output
}

/// The active Vim editing mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VimMode {
    /// Normal mode: keys are commands rather than inserted text.
    #[default]
    Normal,
    /// Insert mode: ordinary text editor bindings apply.
    Insert,
    /// Visual-line mode: motions select whole source lines.
    VisualLine,
}

/// One key understood by the bounded Vim state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VimKey {
    Character(char),
    Escape,
    Other,
}

/// A motion in the supported Vim subset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VimMotion {
    Left,
    Down,
    Up,
    Right,
    WordLeft,
    WordRight,
    WordEnd,
    Home,
    End,
    DocumentStart,
    DocumentEnd,
    Line,
}

/// One result of processing a Vim key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VimAction {
    Ignore,
    LeaveInsert,
    EnterInsert,
    EnterInsertAfter,
    EnterInsertAtHome,
    EnterInsertAtEnd,
    EnterInsertAbove,
    EnterInsertBelow,
    Motion(VimMotion, u16),
    DeleteCharacters(u16),
    DeleteLines(u16),
    YankLines(u16),
    DeleteSelection,
    YankSelection,
    PasteAfter(u16),
    PasteBefore(u16),
    Undo,
    EnterVisualLine,
    LeaveVisualLine,
    GoToLine(u16),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum VimPending {
    #[default]
    None,
    G,
    Delete,
    Yank,
}

/// The pure, bounded state of the supported Vim key sequence parser.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VimState {
    is_enabled: bool,
    mode: VimMode,
    count: u16,
    pending: VimPending,
}

impl VimState {
    /// The default off state for an editor with Vim bindings disabled.
    pub const fn disabled() -> VimState {
        VimState {
            is_enabled: false,
            mode: VimMode::Normal,
            count: 0,
            pending: VimPending::None,
        }
    }

    /// Whether Vim key handling is enabled.
    pub fn is_enabled(self) -> bool {
        self.is_enabled
    }

    /// The status-line mode, even when the feature is disabled.
    pub fn mode(self) -> VimMode {
        self.mode
    }

    fn reset(self, is_enabled: bool) -> VimState {
        VimState {
            is_enabled,
            mode: VimMode::Normal,
            count: 0,
            pending: VimPending::None,
        }
    }

    /// Enable Vim key handling and return to normal mode.
    pub fn enable(self) -> VimState {
        self.reset(true)
    }

    /// Disable Vim key handling and return to normal mode.
    pub fn disable(self) -> VimState {
        self.reset(false)
    }

    /// Process one key and return the state and editor command it produces.
    pub fn process(self, key: VimKey) -> (VimState, VimAction) {
        if !self.is_enabled {
            return (self, VimAction::Ignore);
        }
        if self.mode == VimMode::Insert {
            return match key {
                VimKey::Escape => (
                    VimState {
                        mode: VimMode::Normal,
                        ..self
                    },
                    VimAction::LeaveInsert,
                ),
                VimKey::Character(_) | VimKey::Other => (self, VimAction::Ignore),
            };
        }
        if key == VimKey::Escape {
            return (
                VimState {
                    mode: VimMode::Normal,
                    count: 0,
                    pending: VimPending::None,
                    ..self
                },
                if self.mode == VimMode::VisualLine {
                    VimAction::LeaveVisualLine
                } else {
                    VimAction::Ignore
                },
            );
        }
        self.process_command(key)
    }

    fn process_command(self, key: VimKey) -> (VimState, VimAction) {
        let VimKey::Character(character) = key else {
            return (self.clear_sequence(), VimAction::Ignore);
        };
        if character.is_ascii_digit() && (character != '0' || self.count > 0) {
            let digit = character
                .to_digit(10)
                .and_then(|digit| u16::try_from(digit).ok())
                .unwrap_or_default();
            return (
                VimState {
                    count: self.count.saturating_mul(10).saturating_add(digit).min(999),
                    ..self
                },
                VimAction::Ignore,
            );
        }
        if self.mode == VimMode::VisualLine {
            return self.visual_command(character);
        }
        self.normal_command(character)
    }

    fn normal_command(self, character: char) -> (VimState, VimAction) {
        let count = self.count.max(1);
        let pending = self.pending;
        if pending == VimPending::G && character == 'g' {
            return self.finish(VimAction::Motion(VimMotion::DocumentStart, count));
        }
        if pending == VimPending::Delete && character == 'd' {
            return self.finish(VimAction::DeleteLines(count));
        }
        if pending == VimPending::Yank && character == 'y' {
            return self.finish(VimAction::YankLines(count));
        }
        let action = match character {
            'g' => return (self.with_pending(VimPending::G), VimAction::Ignore),
            'd' => return (self.with_pending(VimPending::Delete), VimAction::Ignore),
            'y' => return (self.with_pending(VimPending::Yank), VimAction::Ignore),
            'h' => VimAction::Motion(VimMotion::Left, count),
            'j' => VimAction::Motion(VimMotion::Down, count),
            'k' => VimAction::Motion(VimMotion::Up, count),
            'l' => VimAction::Motion(VimMotion::Right, count),
            'w' => VimAction::Motion(VimMotion::WordRight, count),
            'b' => VimAction::Motion(VimMotion::WordLeft, count),
            'e' => VimAction::Motion(VimMotion::WordEnd, count),
            '0' => VimAction::Motion(VimMotion::Home, count),
            '$' => VimAction::Motion(VimMotion::End, count),
            'G' if self.count > 0 => VimAction::GoToLine(count),
            'G' => VimAction::Motion(VimMotion::DocumentEnd, 1),
            'i' => VimAction::EnterInsert,
            'a' => VimAction::EnterInsertAfter,
            'I' => VimAction::EnterInsertAtHome,
            'A' => VimAction::EnterInsertAtEnd,
            'o' => VimAction::EnterInsertBelow,
            'O' => VimAction::EnterInsertAbove,
            'x' => VimAction::DeleteCharacters(count),
            'p' => VimAction::PasteAfter(count),
            'P' => VimAction::PasteBefore(count),
            'u' => VimAction::Undo,
            'v' | 'V' => {
                return (
                    VimState {
                        mode: VimMode::VisualLine,
                        count: 0,
                        pending: VimPending::None,
                        ..self
                    },
                    VimAction::EnterVisualLine,
                );
            }
            _ => VimAction::Ignore,
        };
        if matches!(
            action,
            VimAction::EnterInsert
                | VimAction::EnterInsertAfter
                | VimAction::EnterInsertAtHome
                | VimAction::EnterInsertAtEnd
                | VimAction::EnterInsertAbove
                | VimAction::EnterInsertBelow
        ) {
            return (
                VimState {
                    mode: VimMode::Insert,
                    count: 0,
                    pending: VimPending::None,
                    ..self
                },
                action,
            );
        }
        self.finish(action)
    }

    fn visual_command(self, character: char) -> (VimState, VimAction) {
        let count = self.count.max(1);
        let action = match character {
            'h' => VimAction::Motion(VimMotion::Left, count),
            'j' => VimAction::Motion(VimMotion::Down, count),
            'k' => VimAction::Motion(VimMotion::Up, count),
            'l' => VimAction::Motion(VimMotion::Right, count),
            'w' => VimAction::Motion(VimMotion::WordRight, count),
            'b' => VimAction::Motion(VimMotion::WordLeft, count),
            'e' => VimAction::Motion(VimMotion::WordEnd, count),
            '0' => VimAction::Motion(VimMotion::Home, count),
            '$' => VimAction::Motion(VimMotion::End, count),
            'd' | 'x' => VimAction::DeleteSelection,
            'y' => VimAction::YankSelection,
            'v' | 'V' => VimAction::LeaveVisualLine,
            _ => VimAction::Ignore,
        };
        if matches!(
            action,
            VimAction::DeleteSelection | VimAction::YankSelection | VimAction::LeaveVisualLine
        ) {
            (
                VimState {
                    mode: VimMode::Normal,
                    count: 0,
                    pending: VimPending::None,
                    ..self
                },
                action,
            )
        } else {
            self.finish(action)
        }
    }

    fn finish(self, action: VimAction) -> (VimState, VimAction) {
        (
            VimState {
                count: 0,
                pending: VimPending::None,
                ..self
            },
            action,
        )
    }

    fn with_pending(self, pending: VimPending) -> VimState {
        VimState {
            count: self.count,
            pending,
            ..self
        }
    }

    fn clear_sequence(self) -> VimState {
        VimState {
            count: 0,
            pending: VimPending::None,
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    const AFF: &str = include_str!("../tests/fixtures/synthetic.aff");
    const DIC: &str = include_str!("../tests/fixtures/synthetic.dic");

    fn synthetic() -> super::Dictionary {
        super::Dictionary::parse_hunspell(AFF, DIC).expect("synthetic dictionary")
    }

    #[test]
    fn affixes_expand_and_suggestions_rank_deterministically() {
        let dictionary = synthetic();
        for word in ["walk", "walks", "unwalk", "unwalks", "cities"] {
            assert!(dictionary.is_correct(word, &[]), "missing {word}");
        }
        assert_eq!(dictionary.suggestions("wurld", 5), vec!["world"]);
    }

    #[test]
    fn source_spellcheck_skips_code_links_and_urls() {
        let dictionary = synthetic();
        let state = super::highlight::LineState::start(crate::Format::Markdown);
        let (spans, next) = super::spellcheck_line(
            state.clone(),
            "hello bork [[bork]] https://bork.example ftp://bork.example mailto:bork@example.test `bork`",
            &dictionary,
            &[],
        );
        let misses: Vec<String> = spans
            .iter()
            .filter(|span| span.category == super::highlight::Category::Misspelling)
            .map(|span| {
                "hello bork [[bork]] https://bork.example ftp://bork.example mailto:bork@example.test `bork`"[span.start..span.end].to_owned()
            })
            .collect();
        assert_eq!(misses, vec!["bork"]);
        let (opening, code_state) =
            super::spellcheck_line(state.clone(), "```text", &dictionary, &[]);
        assert_eq!(opening[0].category, super::highlight::Category::Delimiter);
        let (code, _) = super::spellcheck_line(code_state, "bork", &dictionary, &[]);
        assert!(
            !code
                .iter()
                .any(|span| { span.category == super::highlight::Category::Misspelling })
        );
        assert_ne!(next, state);
    }

    #[test]
    fn user_words_are_case_insensitive_and_unsupported_encodings_refuse() {
        let dictionary = synthetic();
        assert!(!dictionary.is_correct("MnemeWord", &[]));
        let expanded = dictionary.with_user_words("MnemeWord");
        assert!(expanded.is_correct("mnemeword", &[]));
        assert!(super::Dictionary::parse_hunspell("SET ISO-8859-1\n", DIC).is_err());
    }

    #[test]
    fn vim_sequences_count_moves_and_leave_modes_on_escape() {
        let state = super::VimState::default().enable();
        let (state, _) = state.process(super::VimKey::Character('3'));
        let (state, action) = state.process(super::VimKey::Character('j'));
        assert_eq!(action, super::VimAction::Motion(super::VimMotion::Down, 3));
        let (state, _) = state.process(super::VimKey::Character('d'));
        let (state, action) = state.process(super::VimKey::Character('d'));
        assert_eq!(action, super::VimAction::DeleteLines(1));
        let (state, action) = state.process(super::VimKey::Character('V'));
        assert_eq!(state.mode(), super::VimMode::VisualLine);
        assert_eq!(action, super::VimAction::EnterVisualLine);
        let (state, action) = state.process(super::VimKey::Character('y'));
        assert_eq!(state.mode(), super::VimMode::Normal);
        assert_eq!(action, super::VimAction::YankSelection);
        let (state, action) = state.process(super::VimKey::Character('i'));
        assert_eq!(state.mode(), super::VimMode::Insert);
        assert_eq!(action, super::VimAction::EnterInsert);
        let (state, action) = state.process(super::VimKey::Escape);
        assert_eq!(state.mode(), super::VimMode::Normal);
        assert_eq!(action, super::VimAction::LeaveInsert);
    }
}

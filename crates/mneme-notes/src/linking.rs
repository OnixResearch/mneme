//! Wiki-link syntax and deterministic target resolution.
//!
//! Links are derived presentation data: they are parsed from committed source
//! text and resolved against the titles and paths of one catalog. A target that
//! matches no note or more than one note is reported as such and never guessed.
//! [`rewrite`] points links at a renamed note and [`tags`] reads a note's tags;
//! [`blocks`] reads the block ids a note names and its references to blocks.

pub mod blocks;
pub mod comments;
pub mod media;
pub mod mentions;
pub(crate) mod prose;
pub mod rewrite;
pub mod tags;
pub mod web;

/// Prefix of the logical path an archived note is moved under.
pub const ARCHIVE_PREFIX: &str = "archive/";

/// One parsed wiki link before resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WikiLink {
    pub label: String,
    pub target: String,
}

/// Why a link did not resolve to exactly one note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkProblem {
    Unresolved,
    Ambiguous,
}

/// The outcome of resolving one link target against a catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// Exactly one authorized note matches the target.
    Resolved(mneme_core::RecordId),
    /// No authorized note matches the target.
    Unresolved,
    /// More than one authorized note matches the target.
    Ambiguous,
}

impl Resolution {
    /// The resolved note, if exactly one matched.
    pub fn document(self) -> Option<mneme_core::RecordId> {
        match self {
            Resolution::Resolved(document) => Some(document),
            Resolution::Unresolved | Resolution::Ambiguous => None,
        }
    }

    /// Why the target did not resolve, if it did not.
    pub fn problem(self) -> Option<LinkProblem> {
        match self {
            Resolution::Resolved(_) => None,
            Resolution::Unresolved => Some(LinkProblem::Unresolved),
            Resolution::Ambiguous => Some(LinkProblem::Ambiguous),
        }
    }
}

/// One outgoing wiki link with its derived resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteLink {
    pub label: String,
    pub target: String,
    pub resolved: Option<mneme_core::RecordId>,
    pub problem: Option<LinkProblem>,
}

impl NoteLink {
    /// Resolve one parsed link.
    pub fn resolve(link: &WikiLink, resolver: &Resolver) -> NoteLink {
        let resolution = resolver.resolve(&link.target);
        NoteLink {
            label: link.label.clone(),
            target: link.target.clone(),
            resolved: resolution.document(),
            problem: resolution.problem(),
        }
    }
}

/// Note identities indexed by every name a link may use.
///
/// A note answers to its title, aliases, full logical path and that path
/// without its extension, each compared after [`normalize`]. A target that
/// matches none of those names may name a note by its file name without the
/// extension, as Obsidian links do; the file name is only consulted then, so it
/// never makes a title, alias or path match ambiguous.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resolver {
    names: std::collections::BTreeMap<String, std::collections::BTreeSet<mneme_core::RecordId>>,
    file_names:
        std::collections::BTreeMap<String, std::collections::BTreeSet<mneme_core::RecordId>>,
}

impl Resolver {
    /// Index the names of every `(document, title, path)` triple.
    pub fn from_names<'a>(
        notes: impl IntoIterator<Item = (mneme_core::RecordId, &'a str, Option<&'a str>)>,
    ) -> Resolver {
        Resolver::from_names_and_aliases(
            notes
                .into_iter()
                .map(|(document, title, path)| (document, title, path, &[][..])),
        )
    }

    /// Index titles, aliases, and paths for each note.
    pub fn from_names_and_aliases<'a>(
        notes: impl IntoIterator<Item = (mneme_core::RecordId, &'a str, Option<&'a str>, &'a [String])>,
    ) -> Resolver {
        let mut names: std::collections::BTreeMap<
            String,
            std::collections::BTreeSet<mneme_core::RecordId>,
        > = std::collections::BTreeMap::new();
        let mut file_names: std::collections::BTreeMap<
            String,
            std::collections::BTreeSet<mneme_core::RecordId>,
        > = std::collections::BTreeMap::new();
        for (document, title, path, aliases) in notes {
            for name in link_names(title, path) {
                names.entry(name).or_default().insert(document);
            }
            for alias in aliases {
                let name = normalize(alias);
                if !name.is_empty() {
                    names.entry(name).or_default().insert(document);
                }
            }
            if let Some(name) = path.and_then(file_name) {
                file_names.entry(name).or_default().insert(document);
            }
        }
        Resolver { names, file_names }
    }

    /// Resolve one link target by title, alias, full path or path stem, and
    /// otherwise by file name.
    pub fn resolve(&self, target: &str) -> Resolution {
        let target = normalize(target);
        let Some(documents) = self
            .names
            .get(&target)
            .or_else(|| self.file_names.get(&target))
        else {
            return Resolution::Unresolved;
        };
        let mut matches = documents.iter();
        match (matches.next(), matches.next()) {
            (Some(document), None) => Resolution::Resolved(*document),
            (Some(_), Some(_)) => Resolution::Ambiguous,
            (None, _) => Resolution::Unresolved,
        }
    }
}

/// The normalized file name of a path without its extension, when it has one.
fn file_name(path: &str) -> Option<String> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let normalized = normalize(stem);
    (!normalized.is_empty()).then_some(normalized)
}

/// The normalized names a note answers to: title, path and path stem.
fn link_names(title: &str, path: Option<&str>) -> Vec<String> {
    let mut names = Vec::with_capacity(3);
    names.push(normalize(title));
    if let Some(path) = path {
        names.push(normalize(path));
        if let Some((stem, _)) = path.rsplit_once('.') {
            names.push(normalize(stem));
        }
    }
    names.retain(|name| !name.is_empty());
    names
}

/// Normalize a link target or note title for comparison: collapse runs of
/// whitespace into one space and lowercase the result.
pub fn normalize(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Whether a logical path lies strictly below a slash-terminated folder prefix.
pub(crate) fn is_under_prefix(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix)
        .is_some_and(|rest| !rest.is_empty())
}

/// Whether one logical path is under the archive prefix.
pub fn is_archived_path(path: &str) -> bool {
    is_under_prefix(path, ARCHIVE_PREFIX)
}

/// Extract `[[target]]`, `[[target|alias]]`, and `[[target#heading]]` links
/// from a source in `format`.
///
/// Inline monospace spans are never link sources, and a target repeated with
/// the same label is reported once. In AsciiDoc, inline anchors use
/// `[[id,text]]`, so a comma without an alias pipe is an anchor and skipped,
/// and listing, literal and comment blocks and comment lines are not link
/// sources. In Markdown a comma belongs to the target and fenced code is not
/// a link source.
pub fn wiki_links(source: &str, format: crate::Format) -> Vec<WikiLink> {
    let spans = link_spans(source, format);
    let mut links = Vec::with_capacity(spans.len());
    let mut seen = std::collections::BTreeSet::new();
    for span in spans {
        let Some(link) = parse_wiki_target(&source[span], format) else {
            continue;
        };
        if seen.insert(format!("{}\u{0}{}", normalize(&link.target), link.label)) {
            links.push(link);
        }
    }
    links
}

/// Every line of `source`, with its line break, and whether it is text that
/// links, tags and embeds come from rather than Markdown fenced code, an
/// AsciiDoc listing, literal or comment block or comment line, or one of
/// their delimiters. Lines end as [`crate::lines`] ends them, and Markdown
/// front matter is text whose lines never reach the fence scanner.
pub(crate) fn text_lines(
    source: &str,
    format: crate::Format,
) -> impl Iterator<Item = (&str, bool)> {
    prose::classify(source, format).map(|line| (line.line, line.role != prose::Role::Code))
}

/// `source` rebuilt with its code copied unchanged and every other piece
/// passed to `rewrite`, which appends what it makes of the piece to the
/// output.
///
/// Code is what every reader of a note in `format` takes it to be: Markdown
/// fenced code, AsciiDoc listing, literal and comment blocks and comment
/// lines, and inline code spans, which pair backtick runs of equal length
/// across the lines of a paragraph and never open at an escaped backtick.
/// A piece never crosses a line ending, so `rewrite` sees each line's text
/// outside code in order, with the line ending in its last piece.
pub fn map_prose(
    source: &str,
    format: crate::Format,
    mut rewrite: impl FnMut(&str, &mut String),
) -> String {
    let mut output = String::with_capacity(source.len());
    for stretch in prose::stretches(source, format) {
        if stretch.role == prose::Role::Code {
            output.push_str(stretch.text);
            continue;
        }
        let mut code = prose::CodeSpans::of(&stretch);
        let mut start = 0_usize;
        for line in crate::lines::of(stretch.text) {
            let end = start.saturating_add(line.len());
            let mut copied = start;
            let (next, spans) = code.within(start..end);
            code = next;
            for span in spans {
                rewrite(
                    stretch.text.get(copied..span.start).unwrap_or_default(),
                    &mut output,
                );
                output.push_str(stretch.text.get(span.clone()).unwrap_or_default());
                copied = span.end;
            }
            rewrite(
                stretch.text.get(copied..end).unwrap_or_default(),
                &mut output,
            );
            start = end;
        }
    }
    output
}

/// The byte ranges from each run of `marker` to the next run of exactly as
/// many, markers included; a run no later run matches opens nothing.
pub(crate) fn delimited_spans(line: &str, marker: u8) -> Vec<std::ops::Range<usize>> {
    let bytes = line.as_bytes();
    let mut runs: Vec<std::ops::Range<usize>> = Vec::new();
    let mut position = 0_usize;
    while let Some(byte) = bytes.get(position) {
        if *byte != marker {
            position = position.saturating_add(1);
            continue;
        }
        let start = position;
        while bytes.get(position) == Some(&marker) {
            position = position.saturating_add(1);
        }
        runs.push(start..position);
    }
    // The next run of the same length after each run, found in one pass from
    // the end so a line of unmatched runs stays linear in its run count.
    let mut closer: Vec<Option<usize>> = vec![None; runs.len()];
    let mut later = std::collections::BTreeMap::new();
    for (index, run) in runs.iter().enumerate().rev() {
        if let Some(slot) = closer.get_mut(index) {
            *slot = later.insert(run.len(), index);
        }
    }
    let mut spans = Vec::with_capacity(runs.len() / 2);
    let mut index = 0_usize;
    while let Some(run) = runs.get(index) {
        let close = closer
            .get(index)
            .copied()
            .flatten()
            .and_then(|close| runs.get(close).map(|closing| (close, closing.end)));
        match close {
            Some((close, end)) => {
                spans.push(run.start..end);
                index = close.saturating_add(1);
            }
            None => index = index.saturating_add(1),
        }
    }
    spans
}

/// The byte range of the text between `[[` and `]]` of every wiki-link
/// candidate outside code and comments, in source order.
///
/// On a line, a candidate runs from a `[[` outside inline monospace to the
/// first `]]` after it; one that contains a backtick or a line break is not
/// a candidate, and an unclosed `[[` ends the line. Inline monospace is found
/// across the lines of each paragraph, as [`prose::CodeSpans`] finds it.
pub(crate) fn link_spans(source: &str, format: crate::Format) -> Vec<std::ops::Range<usize>> {
    // Every candidate starts at a `[[`.
    let mut spans = Vec::with_capacity(source.matches("[[").count());
    for stretch in prose::stretches(source, format) {
        if stretch.role == prose::Role::Code {
            continue;
        }
        let mut code = prose::CodeSpans::of(&stretch);
        let mut offset = 0_usize;
        for line in crate::lines::of(stretch.text) {
            let content = crate::lines::without_ending(line);
            let start = stretch.start.saturating_add(offset);
            // An AsciiDoc `[[id]]` that runs into the text it starts is that
            // block's anchor, not a link.
            let anchor = match format {
                crate::Format::AsciiDoc => blocks::inline_anchor(content).map(|range| {
                    start.saturating_add(range.start)..start.saturating_add(range.end)
                }),
                crate::Format::Markdown => None,
            };
            let (next, found) = line_spans(content, offset, code);
            code = next;
            spans.extend(
                found
                    .into_iter()
                    .map(|span| {
                        stretch.start.saturating_add(span.start)
                            ..stretch.start.saturating_add(span.end)
                    })
                    .filter(|span| Some(span) != anchor.as_ref()),
            );
            offset = offset.saturating_add(line.len());
        }
    }
    spans
}

/// The link candidates of one line that starts at byte `start` of the
/// paragraph whose inline code `code` finds, as ranges of that paragraph,
/// and the code spans after reading the line.
fn line_spans<'a>(
    line: &str,
    start: usize,
    code: Box<prose::CodeSpans<'a>>,
) -> (Box<prose::CodeSpans<'a>>, Vec<std::ops::Range<usize>>) {
    // A link takes at least five bytes: `[[`, one target character, `]]`.
    let mut spans = Vec::with_capacity(line.len() / 5);
    let mut code = code;
    let mut search = 0_usize;
    while let Some(found) = line.get(search..).and_then(|rest| rest.find("[[")) {
        let index = search.saturating_add(found);
        let (next, span) = code.at(start.saturating_add(index));
        code = next;
        if let Some(span) = span {
            search = span.end.saturating_sub(start);
            continue;
        }
        let inner = index.saturating_add(2);
        let Some(close) = line[inner..].find("]]") else {
            break;
        };
        let end = inner.saturating_add(close);
        if !line[inner..end].contains('`') {
            spans.push(start.saturating_add(inner)..start.saturating_add(end));
        }
        search = end.saturating_add(2);
    }
    (code, spans)
}

fn parse_wiki_target(raw: &str, format: crate::Format) -> Option<WikiLink> {
    let raw = raw.trim();
    if raw.is_empty() || raw.contains('\n') {
        return None;
    }
    let is_anchor = format == crate::Format::AsciiDoc && raw.contains(',') && !raw.contains('|');
    if is_anchor {
        return None;
    }
    let (target, label) = match raw.split_once('|') {
        Some((target, label)) => (target.trim(), label.trim()),
        None => (raw, raw),
    };
    let target = target.split('#').next().unwrap_or(target).trim();
    if target.is_empty() {
        return None;
    }
    let label = if raw.contains('|') && !label.is_empty() {
        label
    } else {
        target
    };
    Some(WikiLink {
        label: label.to_owned(),
        target: target.to_owned(),
    })
}

/// Derive a stable, readable file slug from a title.
pub fn slug(title: &str) -> String {
    let mut slug = String::new();
    let mut is_dash = false;
    for character in title.chars().flat_map(char::to_lowercase) {
        if character.is_alphanumeric() {
            slug.push(character);
            is_dash = false;
        } else if !is_dash && !slug.is_empty() {
            slug.push('-');
            is_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "note".to_owned()
    } else {
        slug
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(label: &str, target: &str) -> WikiLink {
        WikiLink {
            label: label.to_owned(),
            target: target.to_owned(),
        }
    }

    #[test]
    fn wiki_links_skip_anchors_code_and_comments() {
        let source = "\
[[Target Note]]
[[target note|alias]]
[[Other#Heading]]
[[anchor,Anchor label]]
`[[Inline]]`
----
[[InListing]]
----
////
[[InComment]]
////
[[Same]] and [[Same]]
";
        assert_eq!(
            wiki_links(source, crate::Format::AsciiDoc),
            vec![
                link("Target Note", "Target Note"),
                link("alias", "target note"),
                link("Other", "Other"),
                link("Same", "Same"),
            ]
        );
    }

    #[test]
    fn asciidoc_blocks_close_only_at_their_own_whole_delimiter() {
        let source = "\
----
....
[[InListing]]
----
//// explanation
[[AfterComment]]
//////
[[InComment]]
////
[[StillComment]]
//////
[[Last]]
";
        assert_eq!(
            wiki_links(source, crate::Format::AsciiDoc),
            vec![link("AfterComment", "AfterComment"), link("Last", "Last")]
        );
    }

    #[test]
    fn code_spans_pair_backtick_runs_of_equal_length() {
        assert_eq!(
            wiki_links("``[[Hidden]]`` ` [[Shown]]", crate::Format::Markdown),
            vec![link("Shown", "Shown")]
        );
        assert_eq!(
            wiki_links(
                "a ``x\n[[Hidden]]\ny`` [[Shown]]\n\n``\n[[Next]]",
                crate::Format::Markdown
            ),
            vec![link("Shown", "Shown"), link("Next", "Next")],
            "a span crosses lines but not a blank line"
        );
        assert_eq!(
            wiki_links("\\` [[Shown]] `[[Hidden]]`", crate::Format::Markdown),
            vec![link("Shown", "Shown")],
            "an escaped backtick opens no span"
        );
    }

    #[test]
    fn asciidoc_comment_lines_are_not_link_sources() {
        let source = "// [[Commented]] image::x[]\n//// note [[AlsoCommented]]\n[[Real]]\n";
        assert_eq!(
            wiki_links(source, crate::Format::AsciiDoc),
            vec![link("Real", "Real")]
        );
        assert_eq!(
            wiki_links("[[Real]] // not a comment line\n", crate::Format::AsciiDoc),
            vec![link("Real", "Real")]
        );
    }

    #[test]
    fn markdown_links_skip_fences_but_not_rules_or_commas() {
        let source = "\
[[Paris, France]]
----
[[Between Rules]]
----
```text
[[InFence]]
~~~
[[StillFenced]]
```
`[[Inline]]` ![[Embedded]]
~~~
[[InTildes]]
~~~
";
        assert_eq!(
            wiki_links(source, crate::Format::Markdown),
            vec![
                link("Paris, France", "Paris, France"),
                link("Between Rules", "Between Rules"),
                link("Embedded", "Embedded"),
            ]
        );
    }

    #[test]
    fn wiki_links_skip_literal_and_listing_blocks() {
        let source = "\
[[Visible]]
....
[[InLiteral]]
....
----
[[InListing]]
----
A quoted line still links [[InParagraph]]
";
        assert_eq!(
            wiki_links(source, crate::Format::AsciiDoc),
            vec![
                link("Visible", "Visible"),
                link("InParagraph", "InParagraph")
            ]
        );
    }

    #[test]
    fn an_unclosed_link_ends_the_line_without_dropping_earlier_links() {
        assert_eq!(
            wiki_links("[[One]] then [[unclosed\n[[Two]]", crate::Format::AsciiDoc),
            vec![link("One", "One"), link("Two", "Two")]
        );
    }

    #[test]
    fn slugs_are_readable_and_stable() {
        assert_eq!(slug("Mneme Kickoff"), "mneme-kickoff");
        assert_eq!(slug("  A  B  "), "a-b");
        assert_eq!(slug("???"), "note");
        assert_eq!(slug("Über Café"), "über-café");
    }

    #[test]
    fn resolution_matches_title_path_and_stem_and_refuses_to_guess() {
        let alpha = mneme_core::RecordId::from_bytes([1; 16]);
        let beta = mneme_core::RecordId::from_bytes([2; 16]);
        let resolver = Resolver::from_names([
            (alpha, "Alpha Note", Some("alpha-note.adoc")),
            (beta, "Beta", Some("notes/beta.adoc")),
        ]);
        assert_eq!(
            resolver.resolve(" alpha   note "),
            Resolution::Resolved(alpha)
        );
        assert_eq!(resolver.resolve("ALPHA-NOTE"), Resolution::Resolved(alpha));
        assert_eq!(resolver.resolve("notes/beta"), Resolution::Resolved(beta));
        assert_eq!(
            resolver.resolve("notes/beta.adoc"),
            Resolution::Resolved(beta)
        );
        assert_eq!(resolver.resolve("Missing"), Resolution::Unresolved);
        let gamma = mneme_core::RecordId::from_bytes([3; 16]);
        let ambiguous = Resolver::from_names([
            (alpha, "Alpha Note", Some("alpha-note.adoc")),
            (gamma, "alpha note", Some("other.adoc")),
        ]);
        assert_eq!(ambiguous.resolve("Alpha Note"), Resolution::Ambiguous);
        assert_eq!(ambiguous.resolve("other"), Resolution::Resolved(gamma));
    }

    #[test]
    fn aliases_resolve_case_insensitively_and_collisions_are_ambiguous() {
        let (alpha, beta, gamma) = (
            mneme_core::RecordId::from_bytes([1; 16]),
            mneme_core::RecordId::from_bytes([2; 16]),
            mneme_core::RecordId::from_bytes([3; 16]),
        );
        let alpha_aliases = vec!["Herb notes".to_owned()];
        let resolver = Resolver::from_names_and_aliases([
            (
                alpha,
                "Garden plan",
                Some("garden.md"),
                alpha_aliases.as_slice(),
            ),
            (
                beta,
                "Shared name",
                Some("beta.md"),
                &["Garden notes".to_owned()],
            ),
            (gamma, "Herb notes", Some("gamma.md"), &[]),
        ]);
        assert_eq!(resolver.resolve("HERB NOTES"), Resolution::Ambiguous);
        assert_eq!(resolver.resolve("garden notes"), Resolution::Resolved(beta));
        assert_eq!(resolver.resolve("garden plan"), Resolution::Resolved(alpha));
    }

    #[test]
    fn a_file_name_resolves_only_when_no_title_or_path_matches() {
        let (deep, named, twin) = (
            mneme_core::RecordId::from_bytes([1; 16]),
            mneme_core::RecordId::from_bytes([2; 16]),
            mneme_core::RecordId::from_bytes([3; 16]),
        );
        let resolver = Resolver::from_names([
            (deep, "Heading title", Some("garden/Seed List.md")),
            (named, "beds", Some("plans/other.md")),
            (twin, "Twin", Some("a/beds.md")),
        ]);
        assert_eq!(resolver.resolve("seed list"), Resolution::Resolved(deep));
        assert_eq!(
            resolver.resolve("beds"),
            Resolution::Resolved(named),
            "a title match wins over another note's file name"
        );
        let shared = Resolver::from_names([
            (deep, "One", Some("a/notes.md")),
            (named, "Two", Some("b/notes.md")),
        ]);
        assert_eq!(shared.resolve("notes"), Resolution::Ambiguous);
    }

    #[test]
    fn archived_paths_need_a_name_under_the_prefix() {
        assert!(is_archived_path("archive/alpha.adoc"));
        assert!(!is_archived_path("archive/"));
        assert!(!is_archived_path("notes/archive/alpha.adoc"));
    }
}

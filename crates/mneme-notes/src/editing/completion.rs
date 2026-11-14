//! `[[` link completion from the vault index.
//!
//! When the caret sits after an unclosed `[[` on its line, the text between
//! them is the prefix to complete. Candidates are the indexed notes whose
//! normalized title or path contains the normalized prefix: title prefixes
//! first, then other title matches, then path matches, each in listing order.

/// Candidates one completion offers.
pub const CANDIDATE_LIMIT: usize = 8;

/// Bytes of prefix a completion considers.
pub const PREFIX_LIMIT: usize = 200;

/// An open `[[` before the caret and the text typed after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context {
    /// Where the prefix starts: just after the `[[`.
    pub start: crate::editing::Caret,
    /// The caret, where the prefix ends.
    pub end: crate::editing::Caret,
    pub prefix: String,
}

/// One note a completion offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub document: mneme_core::RecordId,
    pub title: String,
    pub path: String,
}

impl Candidate {
    /// The text that replaces the prefix: the title and the closing `]]`.
    pub fn insertion(&self) -> String {
        format!("{}]]", self.title)
    }
}

/// The completion context of a caret on `line`, if it is inside an open
/// `[[`: no `]]`, `|`, `#` or `[` between the `[[` and the caret.
pub fn context(line: &str, caret: crate::editing::Caret) -> Option<Context> {
    let before = line.get(..caret.column)?;
    let open = before.rfind("[[")?;
    let start = open + 2;
    let prefix = &before[start..];
    let is_open = !prefix.contains(['|', '#', '[', ']']);
    (is_open && prefix.len() <= PREFIX_LIMIT).then(|| Context {
        start: crate::editing::Caret {
            line: caret.line,
            column: start,
        },
        end: caret,
        prefix: prefix.to_owned(),
    })
}

/// The notes of `index` that complete `prefix`, at most [`CANDIDATE_LIMIT`].
pub fn candidates(index: &crate::vault::NoteIndex, prefix: &str) -> Vec<Candidate> {
    let wanted = crate::linking::normalize(prefix);
    let mut ranked: Vec<(u8, usize, &crate::vault::NoteSummary)> = index
        .notes()
        .enumerate()
        .filter_map(|(position, note)| {
            let title = crate::linking::normalize(&note.title);
            let rank = if title.starts_with(&wanted) {
                0
            } else if title.contains(&wanted) {
                1
            } else if crate::linking::normalize(&note.path).contains(&wanted) {
                2
            } else {
                return None;
            };
            Some((rank, position, note))
        })
        .collect();
    ranked.sort_by_key(|(rank, position, _)| (*rank, *position));
    ranked
        .into_iter()
        .take(CANDIDATE_LIMIT)
        .map(|(_, _, note)| Candidate {
            document: note.document,
            title: note.title.clone(),
            path: note.path.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(column: usize) -> crate::editing::Caret {
        crate::editing::Caret { line: 3, column }
    }

    #[test]
    fn an_open_link_before_the_caret_is_a_context() {
        let line = "See [[Proj and [[Alpha Be";
        let context = context(line, at(line.len())).expect("context");
        assert_eq!(context.prefix, "Alpha Be");
        assert_eq!(context.start, at(17));
        assert_eq!(context.end, at(line.len()));
        assert_eq!(
            super::context("[[", at(2)).expect("empty prefix").prefix,
            ""
        );
    }

    #[test]
    fn closed_aliased_or_heading_links_are_not_contexts() {
        assert_eq!(context("[[Alpha]] then", at(14)), None);
        assert_eq!(context("[[Alpha|al", at(10)), None);
        assert_eq!(context("[[Alpha#Sec", at(11)), None);
        assert_eq!(context("no link here", at(5)), None);
        assert_eq!(context("[[Alpha", at(99)), None);
        let long = format!("[[{}", "x".repeat(PREFIX_LIMIT + 1));
        assert_eq!(context(&long, at(long.len())), None);
    }

    #[test]
    fn candidates_rank_title_prefixes_then_title_and_path_matches() {
        let index = crate::vault::tests::index(vec![
            crate::vault::tests::note(1, "Beta notes", ""),
            crate::vault::tests::note(2, "Alphabet", ""),
            crate::vault::tests::note(3, "Project alpha", ""),
            crate::vault::tests::note(4, "Zeta", ""),
        ]);
        let titles: Vec<String> = candidates(&index, "ALPHA")
            .into_iter()
            .map(|candidate| candidate.title)
            .collect();
        assert_eq!(titles, vec!["Alphabet", "Project alpha"]);
        let all = candidates(&index, "");
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].insertion(), "Alphabet]]");
    }

    #[test]
    fn candidates_stop_at_the_limit() {
        let notes = (1..=20)
            .map(|byte| crate::vault::tests::note(byte, &format!("Note {byte:02}"), ""))
            .collect();
        let index = crate::vault::tests::index(notes);
        assert_eq!(candidates(&index, "note").len(), CANDIDATE_LIMIT);
    }
}

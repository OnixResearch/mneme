//! Ranking notes and commands by a typed query, for the quick switcher and the
//! command palette.
//!
//! A candidate matches when every query character appears in it in order,
//! ignoring case and runs of spaces. Matches rank by kind — the whole text, a
//! prefix, the start of a word, a substring, then a scattered subsequence —
//! and within a kind by how early and how tightly they match; equal scores
//! keep the candidates' own order.

/// Notes a quick-switcher query returns at most.
pub const NOTE_RESULT_LIMIT: usize = 50;

/// How well a candidate matches a query; a larger score ranks first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Score(u32);

/// The score of `candidate` for `query`, or `None` when it does not match.
/// An empty query matches everything equally.
pub fn score(candidate: &str, query: &str) -> Option<Score> {
    let query = crate::linking::normalize(query);
    if query.is_empty() {
        return Some(Score(0));
    }
    let candidate = crate::linking::normalize(candidate);
    if candidate == query {
        return Some(Score(50_000));
    }
    if candidate.starts_with(&query) {
        return Some(Score(40_000_u32.saturating_sub(length(&candidate))));
    }
    if let Some(position) = candidate.find(&query) {
        let is_word_start = candidate[..position]
            .chars()
            .next_back()
            .is_some_and(|before| matches!(before, ' ' | '/' | '-' | '_' | '.'));
        let base: u32 = if is_word_start { 30_000 } else { 20_000 };
        return Some(Score(base.saturating_sub(length(&candidate[..position]))));
    }
    subsequence(&candidate, &query).map(|gaps| Score(10_000_u32.saturating_sub(gaps)))
}

/// A length as a score penalty, saturating at the penalty range.
fn length(text: &str) -> u32 {
    text.chars()
        .take(9_999)
        .fold(0_u32, |count, _| count.saturating_add(1))
}

/// The characters skipped between the query's characters when they appear in
/// order in `candidate`, or `None` when they do not.
fn subsequence(candidate: &str, query: &str) -> Option<u32> {
    let mut wanted = query.chars().peekable();
    let mut gaps: u32 = 0;
    let mut has_started = false;
    for character in candidate.chars() {
        let Some(next) = wanted.peek() else {
            break;
        };
        if character == *next {
            wanted.next();
            has_started = true;
        } else if has_started {
            gaps = gaps.saturating_add(1);
        }
    }
    wanted.peek().is_none().then_some(gaps.min(9_999))
}

/// The notes of `index` that match `query`, best first, at most
/// [`NOTE_RESULT_LIMIT`]. A title match ranks above a path match of the same
/// kind; archived notes rank below every other match.
pub fn summaries<'a>(
    index: &'a crate::vault::NoteIndex,
    query: &str,
) -> Vec<&'a crate::vault::NoteSummary> {
    let mut ranked: Vec<(Score, bool, &crate::vault::NoteSummary)> = index
        .notes()
        .filter_map(|note| {
            let title = score(&note.title, query);
            let alias = index
                .aliases(note.document)
                .iter()
                .filter_map(|alias| score(alias, query))
                .max();
            let path = score(&note.path, query).map(|Score(value)| Score(value / 2));
            let best = title.max(alias).max(path)?;
            Some((best, crate::linking::is_archived_path(&note.path), note))
        })
        .collect();
    ranked.sort_by(|left, right| left.1.cmp(&right.1).then(right.0.cmp(&left.0)));
    ranked
        .into_iter()
        .take(NOTE_RESULT_LIMIT)
        .map(|(_, _, note)| note)
        .collect()
}

/// The positions of the `labels` that match `query`, best first.
#[allow(unknown_lints, usize_in_public_api)] // positions in the caller's slice
pub fn labels(labels: &[&str], query: &str) -> Vec<usize> {
    let mut ranked: Vec<(Score, usize)> = labels
        .iter()
        .enumerate()
        .filter_map(|(position, label)| score(label, query).map(|value| (value, position)))
        .collect();
    ranked.sort_by(|left, right| right.0.cmp(&left.0).then(left.1.cmp(&right.1)));
    ranked.into_iter().map(|(_, position)| position).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_kinds_rank_whole_prefix_word_substring_then_scattered() {
        let ranked = labels(
            &[
                "Garden plan",
                "Plan",
                "Plant list",
                "Spring plan",
                "Explanation",
                "P l a n s",
                "Other",
            ],
            "plan",
        );
        assert_eq!(
            ranked,
            vec![1, 2, 0, 3, 4, 5],
            "equal scores keep the order"
        );
        assert_eq!(
            labels(&["b", "a"], ""),
            vec![0, 1],
            "an empty query keeps the order"
        );
        assert!(score("Plan", "planet").is_none());
    }

    #[test]
    fn summaries_rank_titles_above_paths_and_archived_last() {
        let mut archived = crate::vault::tests::note(3, "Seed plan", "");
        archived.path = Some("archive/seed-plan.adoc".to_owned());
        let mut by_path = crate::vault::tests::note(2, "Ideas", "");
        by_path.path = Some("plans/ideas.adoc".to_owned());
        let index = crate::vault::tests::index(vec![
            crate::vault::tests::note(1, "Planting", ""),
            by_path,
            archived,
            crate::vault::tests::note(4, "Unrelated", ""),
        ]);
        let titles: Vec<&str> = summaries(&index, "plan")
            .into_iter()
            .map(|note| note.title.as_str())
            .collect();
        assert_eq!(titles, vec!["Planting", "Ideas", "Seed plan"]);
    }

    #[test]
    fn summaries_find_aliases_and_return_the_note_that_owns_them() {
        let index = crate::vault::tests::index(vec![
            crate::vault::tests::markdown_note(
                1,
                "Garden plan",
                "---\naliases: [Herb notes]\n---\n",
            ),
            crate::vault::tests::note(2, "Other", ""),
        ]);
        let found = summaries(&index, "herb");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Garden plan");
    }
}

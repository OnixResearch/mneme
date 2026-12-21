//! Stable bookmark targets and their display and ordering rules.

/// The action a bookmark keeps for one note, heading, or sidebar search.
#[allow(unknown_lints, usize_in_public_api)] // a duplicate heading's outline occurrence
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Target {
    Document {
        document: String,
    },
    Heading {
        document: String,
        heading: String,
        level: u8,
        occurrence: usize,
    },
    Search {
        query: String,
        mode: SearchMode,
    },
}

/// Which sidebar search the target restores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SearchMode {
    Filter,
    Content,
}

/// Which direction an item moves through its ordered list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveDirection {
    Up,
    Down,
}

impl Target {
    /// Bookmark the stable identity of `document`.
    pub fn document(document: mneme_core::RecordId) -> Target {
        Target::Document {
            document: document.to_hex(),
        }
    }

    /// Bookmark a heading within the stable identity of `document`.
    #[allow(unknown_lints, usize_in_public_api)] // the outline occurrence distinguishes duplicates
    pub fn heading(
        document: mneme_core::RecordId,
        heading: &str,
        level: u8,
        occurrence: usize,
    ) -> Target {
        Target::Heading {
            document: document.to_hex(),
            heading: heading.to_owned(),
            level,
            occurrence,
        }
    }
}

/// Add one item unless the same target is already present.
pub fn inserted(items: &[Target], item: Target) -> Vec<Target> {
    if items.contains(&item) {
        return items.to_vec();
    }
    let mut result = Vec::with_capacity(items.len().saturating_add(1));
    result.extend_from_slice(items);
    result.push(item);
    result
}

/// Move one item a single position; a boundary or invalid position is unchanged.
#[allow(unknown_lints, usize_in_public_api)] // the sidebar row position
pub fn moved(items: &[Target], position: usize, direction: MoveDirection) -> Option<Vec<Target>> {
    if position >= items.len() {
        return None;
    }
    let next = match direction {
        MoveDirection::Up => position.checked_sub(1),
        MoveDirection::Down => position
            .checked_add(1)
            .filter(|candidate| *candidate < items.len()),
    }?;
    let mut result = items.to_vec();
    result.swap(position, next);
    Some(result)
}

/// Remove one item, or return `None` for an invalid position.
#[allow(unknown_lints, usize_in_public_api)] // the sidebar row position
pub fn removed(items: &[Target], position: usize) -> Option<Vec<Target>> {
    if position >= items.len() {
        return None;
    }
    let mut result = items.to_vec();
    result.remove(position);
    Some(result)
}

/// Resolve a note target against the current index, excluding archived notes.
pub fn resolve_document(
    target: &Target,
    index: Option<&mneme_notes::vault::NoteIndex>,
) -> Option<mneme_core::RecordId> {
    let document = match target {
        Target::Document { document } | Target::Heading { document, .. } => document,
        Target::Search { query: _, mode: _ } => return None,
    };
    active_note(document, index).map(|note| note.document)
}

/// Name a target from the current note index, never from a stored title.
pub fn label(target: &Target, index: Option<&mneme_notes::vault::NoteIndex>) -> String {
    match target {
        Target::Document { document } => match active_note(document, index) {
            Some(note) => note.title.clone(),
            None => missing_or_waiting(document, index),
        },
        Target::Heading {
            document, heading, ..
        } => match active_note(document, index) {
            Some(note) => format!("{} · {heading}", note.title),
            None => missing_or_waiting(document, index),
        },
        Target::Search { query, mode } => match mode {
            SearchMode::Filter => format!("Filter · {query}"),
            SearchMode::Content => format!("Search · {query}"),
        },
    }
}

fn missing_or_waiting(document: &str, index: Option<&mneme_notes::vault::NoteIndex>) -> String {
    if index.is_none() {
        return "Checking note index…".to_owned();
    }
    let short = document.get(..8).unwrap_or(document);
    format!("Missing note · {short}")
}

fn active_note<'index>(
    document: &str,
    index: Option<&'index mneme_notes::vault::NoteIndex>,
) -> Option<&'index mneme_notes::vault::NoteSummary> {
    let id = mneme_core::RecordId::from_hex(document).ok()?;
    let note = index?.note(id)?;
    if mneme_notes::linking::is_archived_path(&note.path) {
        return None;
    }
    Some(note)
}

#[cfg(test)]
mod tests {
    fn items() -> Vec<super::Target> {
        vec![
            super::Target::Search {
                query: "alpha".to_owned(),
                mode: super::SearchMode::Filter,
            },
            super::Target::Search {
                query: "beta".to_owned(),
                mode: super::SearchMode::Content,
            },
        ]
    }

    #[test]
    fn reordering_and_removal_keep_the_requested_order() {
        let source = items();
        let moved = super::moved(&source, 1, super::MoveDirection::Up).expect("move up");
        assert_eq!(moved[0], source[1]);
        assert_eq!(moved[1], source[0]);
        assert!(super::moved(&source, 0, super::MoveDirection::Up).is_none());
        assert!(super::moved(&source, 1, super::MoveDirection::Down).is_none());
        assert!(super::moved(&source, source.len(), super::MoveDirection::Up).is_none());
        assert_eq!(
            super::removed(&moved, 0).expect("remove"),
            vec![source[0].clone()]
        );
        assert!(super::removed(&moved, 3).is_none());
    }

    #[test]
    fn insertion_deduplicates_equal_targets() {
        let source = items();
        assert_eq!(super::inserted(&source, source[0].clone()), source);
        let addition = super::Target::Search {
            query: "gamma".to_owned(),
            mode: super::SearchMode::Content,
        };
        assert_eq!(
            super::inserted(&source, addition.clone()).last(),
            Some(&addition)
        );
    }
}

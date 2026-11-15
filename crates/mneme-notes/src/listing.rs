//! Which notes the vault list shows, and which of its rows are on screen.
//!
//! A list with tens of thousands of rows cannot build a widget per row on
//! every frame. The shell renders only the rows that intersect the viewport,
//! plus a margin, and fills the space above and below them so the scroll
//! extent stays that of the whole list. [`ranking`] orders notes and commands
//! by a typed query, [`history`] keeps the back and forward history and the
//! open tabs, [`tree`] lays the notes out as folders, [`inbox`] orders the
//! proposals and the activity the inbox lists, [`query`] runs table and board
//! views, and [`graph`] lays out the link graph.

pub mod formula;
pub mod graph;
pub mod history;
pub mod inbox;
pub mod query;
pub mod ranking;
pub mod revisions;
pub mod tree;

/// Whether the vault list includes archived notes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Archived {
    /// Archived notes are hidden, except the note that is open.
    #[default]
    Hidden,
    /// Archived notes are listed.
    Shown,
}

/// The positions in `notes` of the rows the vault list shows, in order.
///
/// A row shows when its title or path contains `filter` case-insensitively.
/// An archived note shows only when archived notes are shown or the note is
/// the one that is open.
#[allow(unknown_lints, usize_in_public_api)] // row positions index the caller's listing
pub fn visible_rows(
    notes: &[crate::vault::NoteSummary],
    filter: &str,
    archived: Archived,
    open: Option<mneme_core::RecordId>,
) -> Vec<usize> {
    let filter = filter.to_lowercase();
    notes
        .iter()
        .enumerate()
        .filter(|(_, note)| {
            let is_open = open == Some(note.document);
            let is_hidden_archive = archived == Archived::Hidden
                && crate::linking::is_archived_path(&note.path)
                && !is_open;
            !is_hidden_archive
                && (filter.is_empty()
                    || note.title.to_lowercase().contains(&filter)
                    || note.path.to_lowercase().contains(&filter))
        })
        .map(|(position, _)| position)
        .collect()
}

/// The scrolled part of a list, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// Distance from the top of the list to the top of the viewport.
    pub offset: f32,
    /// Height of the viewport.
    pub height: f32,
}

/// The rows to render and the empty space around them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    /// The first rendered row.
    pub first: usize,
    /// One past the last rendered row.
    pub end: usize,
    /// Height of the rows above `first`.
    pub space_before: f32,
    /// Height of the rows from `end` to the end of the list.
    pub space_after: f32,
}

/// Rows rendered beyond each edge of the viewport, so a short scroll shows
/// rows that were already built.
pub const OVERSCAN_ROWS: usize = 8;

/// The window of `rows` rows of `row_height` pixels that covers `viewport`.
///
/// A non-positive or non-finite row height renders every row: the window
/// never hides a row it cannot place.
#[allow(unknown_lints, usize_in_public_api)] // row counts index the caller's listing
pub fn window(viewport: Viewport, row_height: f32, rows: usize) -> Window {
    if !row_height.is_finite() || row_height <= 0.0 {
        return Window {
            first: 0,
            end: rows,
            space_before: 0.0,
            space_after: 0.0,
        };
    }
    let first_visible = rows_in(viewport.offset, row_height).min(rows);
    let visible = rows_in(viewport.height, row_height).saturating_add(1);
    let first = first_visible.saturating_sub(OVERSCAN_ROWS);
    let end = first_visible
        .saturating_add(visible)
        .saturating_add(OVERSCAN_ROWS)
        .min(rows);
    Window {
        first,
        end,
        space_before: extent(first, row_height),
        space_after: extent(rows.saturating_sub(end), row_height),
    }
}

/// Whole rows of `row_height` that fit in `length` pixels; zero for a
/// negative or non-finite length.
#[allow(unknown_lints, unchecked_narrowing, platform_dependent_cast)] // a float-to-integer cast saturates, and the value is finite and positive
fn rows_in(length: f32, row_height: f32) -> usize {
    let rows = (length / row_height).floor();
    if !rows.is_finite() || rows <= 0.0 {
        return 0;
    }
    rows as usize
}

/// The height of `rows` rows.
#[allow(unknown_lints, unchecked_narrowing, platform_dependent_cast)] // a row count above f32 precision only blurs the spacer height
const fn extent(rows: usize, row_height: f32) -> f32 {
    rows as f32 * row_height
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(byte: u8, title: &str, path: &str) -> crate::vault::NoteSummary {
        crate::vault::NoteSummary {
            document: mneme_core::RecordId::from_bytes([byte; 16]),
            title: title.to_owned(),
            path: path.to_owned(),
            pending_draft: false,
        }
    }

    fn at(offset: f32, height: f32) -> Viewport {
        Viewport { offset, height }
    }

    #[test]
    fn filter_matches_title_or_path_and_hides_archives_except_the_open_note() {
        let notes = vec![
            summary(1, "Alpha", "alpha.adoc"),
            summary(2, "Beta", "archive/beta.adoc"),
            summary(3, "Gamma", "projects/alpha-plan.adoc"),
        ];
        assert_eq!(visible_rows(&notes, "", Archived::Hidden, None), vec![0, 2]);
        assert_eq!(
            visible_rows(&notes, "", Archived::Shown, None),
            vec![0, 1, 2]
        );
        let open = Some(mneme_core::RecordId::from_bytes([2; 16]));
        assert_eq!(
            visible_rows(&notes, "", Archived::Hidden, open),
            vec![0, 1, 2]
        );
        assert_eq!(
            visible_rows(&notes, "ALPHA", Archived::Hidden, None),
            vec![0, 2]
        );
        assert_eq!(
            visible_rows(&notes, "beta", Archived::Hidden, open),
            vec![1]
        );
    }

    #[test]
    fn the_rendered_rows_cover_the_viewport_with_overscan_and_keep_the_extent() {
        let rendered = window(at(1000.0, 300.0), 30.0, 10_000);
        assert_eq!(rendered.first, 33 - OVERSCAN_ROWS);
        assert_eq!(rendered.end, 33 + 11 + OVERSCAN_ROWS);
        let built = rendered.end - rendered.first;
        let total = rendered.space_before + extent(built, 30.0) + rendered.space_after;
        assert!((total - 300_000.0).abs() < 0.5, "{total}");
    }

    #[test]
    fn the_rendered_rows_are_clamped_at_both_ends() {
        let top = window(at(0.0, 600.0), 30.0, 5);
        assert_eq!((top.first, top.end), (0, 5));
        assert_eq!(top.space_before, 0.0);
        assert_eq!(top.space_after, 0.0);
        let past = window(at(1.0e9, 600.0), 30.0, 100);
        assert_eq!(past.end, 100);
        assert!(past.first <= past.end);
        let negative = window(at(-50.0, 90.0), 30.0, 100);
        assert_eq!(negative.first, 0);
    }

    #[test]
    fn an_unusable_row_height_renders_every_row() {
        for height in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            let rendered = window(at(10.0, 10.0), height, 7);
            assert_eq!((rendered.first, rendered.end), (0, 7));
        }
    }
}

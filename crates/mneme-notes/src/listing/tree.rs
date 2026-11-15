//! The vault as folders: the directories of the notes' paths, each listed
//! before its notes and collapsible.
//!
//! Rows come in display order — at each level, folders by name and then notes
//! by title — so the shell can window them like the flat list.

/// One row of the folder view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// A directory: its full path, its last segment, its depth, whether it
    /// is collapsed, and how many notes it holds at any depth.
    Folder {
        path: String,
        name: String,
        depth: u16,
        is_collapsed: bool,
        notes: u32,
    },
    /// A note at its directory's depth plus one.
    Note {
        summary: crate::vault::NoteSummary,
        depth: u16,
    },
}

/// The rows of the folder view of `notes`, with the folders whose paths are
/// in `collapsed` showing no rows beneath them.
pub fn rows<'a>(
    notes: impl Iterator<Item = &'a crate::vault::NoteSummary>,
    collapsed: &std::collections::BTreeSet<String>,
) -> Vec<Row> {
    let mut placed: Vec<(Vec<&'a str>, &'a crate::vault::NoteSummary)> = notes
        .map(|note| {
            let segments: Vec<&str> = note.path.split('/').collect();
            let folders = segments
                .split_last()
                .map_or(&[][..], |(_, folders)| folders);
            (folders.to_vec(), note)
        })
        .collect();
    placed.sort_by(|(left_folders, left), (right_folders, right)| {
        display_order((left_folders, left), (right_folders, right))
    });
    let counts = folder_counts(&placed);
    let mut rows = Vec::with_capacity(placed.len().saturating_add(counts.len()));
    let mut shown: &[&str] = &[];
    for (folders, note) in &placed {
        let shared = shown
            .iter()
            .zip(folders.iter())
            .take_while(|(left, right)| left == right)
            .count();
        // The depth of the first collapsed folder on this path, if any.
        let hidden_below = (1..=folders.len())
            .find(|depth| collapsed.contains(&folders.get(..*depth).unwrap_or_default().join("/")));
        for depth in shared..folders.len() {
            if hidden_below.is_some_and(|hidden| depth >= hidden) {
                break;
            }
            let path = folders.get(..=depth).unwrap_or_default().join("/");
            rows.push(Row::Folder {
                name: folders.get(depth).copied().unwrap_or_default().to_owned(),
                depth: depth_of(depth),
                is_collapsed: collapsed.contains(&path),
                notes: counts.get(&path).copied().unwrap_or(0),
                path,
            });
        }
        shown = folders;
        if hidden_below.is_none() {
            rows.push(Row::Note {
                summary: (*note).clone(),
                depth: depth_of(folders.len()),
            });
        }
    }
    rows
}

/// A depth as a row stores it; paths are far shallower than the bound.
fn depth_of(depth: usize) -> u16 {
    (0..depth).fold(0_u16, |total, _| total.saturating_add(1))
}

/// Display order: at each level folders by name come before the notes, and
/// notes sort by title, then path.
fn display_order(
    (left_folders, left): (&[&str], &crate::vault::NoteSummary),
    (right_folders, right): (&[&str], &crate::vault::NoteSummary),
) -> std::cmp::Ordering {
    for (left_folder, right_folder) in left_folders.iter().zip(right_folders.iter()) {
        let order = left_folder.cmp(right_folder);
        if order != std::cmp::Ordering::Equal {
            return order;
        }
    }
    // A note in a subfolder comes before the notes beside that subfolder.
    right_folders.len().cmp(&left_folders.len()).then_with(|| {
        crate::linking::normalize(&left.title)
            .cmp(&crate::linking::normalize(&right.title))
            .then_with(|| left.path.cmp(&right.path))
    })
}

/// How many notes each folder holds at any depth, by folder path.
fn folder_counts(
    placed: &[(Vec<&str>, &crate::vault::NoteSummary)],
) -> std::collections::BTreeMap<String, u32> {
    let mut counts = std::collections::BTreeMap::new();
    for (folders, _) in placed {
        for depth in 1..=folders.len() {
            let count: &mut u32 = counts
                .entry(folders.get(..depth).unwrap_or_default().join("/"))
                .or_insert(0);
            *count = count.saturating_add(1);
        }
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(byte: u8, title: &str, path: &str) -> crate::vault::NoteSummary {
        crate::vault::NoteSummary {
            document: crate::vault::tests::id(byte),
            title: title.to_owned(),
            path: path.to_owned(),
            pending_draft: false,
        }
    }

    fn shape(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::Folder {
                    name,
                    depth,
                    is_collapsed,
                    notes,
                    ..
                } => format!(
                    "{depth}:{name}/{}{notes}",
                    if *is_collapsed { "+" } else { "" }
                ),
                Row::Note { summary, depth } => format!("{depth}:{}", summary.title),
            })
            .collect()
    }

    #[test]
    fn folders_come_first_by_name_then_titles_and_collapse_hides_rows() {
        let notes = [
            summary(1, "Zeta", "zeta.md"),
            summary(2, "Beds", "garden/beds.md"),
            summary(3, "Alpha", "alpha.md"),
            summary(4, "Peas", "garden/seeds/peas.md"),
            summary(5, "Daily", "journal/daily.md"),
        ];
        assert_eq!(
            shape(&rows(notes.iter(), &std::collections::BTreeSet::new())),
            vec![
                "0:garden/2",
                "1:seeds/1",
                "2:Peas",
                "1:Beds",
                "0:journal/1",
                "1:Daily",
                "0:Alpha",
                "0:Zeta",
            ]
        );
        let collapsed = std::collections::BTreeSet::from(["garden".to_owned()]);
        assert_eq!(
            shape(&rows(notes.iter(), &collapsed)),
            vec!["0:garden/+2", "0:journal/1", "1:Daily", "0:Alpha", "0:Zeta"]
        );
    }
}

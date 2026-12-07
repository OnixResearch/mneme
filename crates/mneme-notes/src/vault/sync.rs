//! A folder of notes shared between devices by a file-sync tool.
//!
//! Syncthing, Dropbox, Nextcloud, iCloud Drive or git can carry a folder
//! vault's note files between devices while each device keeps its own
//! workspace. When two devices change one note before the tool has carried
//! either change across, Syncthing, Dropbox and Nextcloud keep the other
//! device's bytes as a copy beside the note, and a git merge leaves conflict
//! markers in it. [`copy_of`] recognises the copies by name, so a folder scan
//! reports them as conflicts instead of importing them as new notes;
//! [`has_merge_markers`] recognises an unfinished git merge; [`compare`] lists
//! the lines that differ between a note and its copy; and [`ignored`] keeps the
//! per-device workspace out of the tools that read ignore files. Nothing here
//! reads a file.

pub mod merge;

/// Cells of the line table [`compare`] fills at most: the product of the line
/// counts of the two differing middles. A larger difference is shown as every
/// line of one side removed and every line of the other added.
pub const COMPARE_CELL_LIMIT: usize = 1_000_000;

/// The ignore-file line that keeps the per-device workspace out of git and
/// Syncthing: the workspace directory at the folder's root.
pub const WORKSPACE_IGNORE_LINE: &str = "/.mneme";

/// A copy a file-sync tool left beside a note it could not merge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// The copy's path relative to the folder, with `/` separators.
    pub copy: String,
    /// The path of the note the copy is another version of.
    pub original: String,
}

/// Which text a compared line belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The line is in both texts.
    Kept,
    /// The line is only in the first text.
    Removed,
    /// The line is only in the second text.
    Added,
}

/// One line of a comparison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub change: Change,
    pub text: String,
}

/// The note path a conflict copy's path belongs to, when the file name has a
/// form a file-sync tool gives its copies:
/// `name.sync-conflict-20260501-101010-ABCDEFG.md` (Syncthing),
/// `name (Ann's conflicted copy 2026-05-01).md` (Dropbox) or
/// `name (conflicted copy 2026-05-01 101010).md` (Nextcloud). Also proposes
/// an original for `name 2.md` (iCloud Drive) and `name-LAPTOP.md` (OneDrive).
/// These last two are ambiguous: the caller must find an existing original
/// beside the candidate before treating it as a copy.
pub fn copy_of(path: &str) -> Option<String> {
    let (folder, name) = match path.rsplit_once('/') {
        Some((folder, name)) => (Some(folder), name),
        None => (None, path),
    };
    let (stem, extension) = name.rsplit_once('.')?;
    let explicit = syncthing_stem(stem).or_else(|| bracketed_stem(stem));
    // Do not reinterpret an invalid Syncthing stamp's last component as a
    // OneDrive device name.
    let original = if stem.contains(".sync-conflict-") {
        explicit
    } else {
        explicit
            .or_else(|| numbered_stem(stem))
            .or_else(|| device_stem(stem))
    }?;
    if original.is_empty() {
        return None;
    }
    Some(match folder {
        Some(folder) => format!("{folder}/{original}.{extension}"),
        None => format!("{original}.{extension}"),
    })
}

/// The stem before a Syncthing conflict suffix: `.sync-conflict-`, an
/// eight-digit date, a six-digit time and the device's short identity.
fn syncthing_stem(stem: &str) -> Option<&str> {
    let (original, stamp) = stem.rsplit_once(".sync-conflict-")?;
    let mut parts = stamp.splitn(3, '-');
    let date = parts.next()?;
    let time = parts.next()?;
    let device = parts.next()?;
    let is_digits = |text: &str, length: usize| {
        text.len() == length && text.bytes().all(|byte| byte.is_ascii_digit())
    };
    let is_device = !device.is_empty() && device.bytes().all(|byte| byte.is_ascii_alphanumeric());
    (is_digits(date, 8) && is_digits(time, 6) && is_device).then_some(original)
}

/// The stem before a trailing parenthesised `conflicted copy` note, as Dropbox
/// and Nextcloud write it.
fn bracketed_stem(stem: &str) -> Option<&str> {
    let (original, remark) = stem.strip_suffix(')')?.rsplit_once(" (")?;
    remark.contains("conflicted copy").then_some(original)
}

/// Finder's duplicate numbering starts at two and has no leading zero.
fn numbered_stem(stem: &str) -> Option<&str> {
    let (original, suffix) = stem.rsplit_once(' ')?;
    let is_number = suffix.bytes().all(|byte| byte.is_ascii_digit()) && !suffix.starts_with('0');
    (is_number && suffix.parse::<u32>().is_ok_and(|number| number >= 2)).then_some(original)
}

/// A device name is uppercase ASCII and contains a letter. Recognize the
/// common compound Windows device names before testing a single suffix.
fn device_stem(stem: &str) -> Option<&str> {
    let (original, suffix) = stem.rsplit_once('-')?;
    if suffix.is_empty()
        || !suffix
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
    {
        return None;
    }
    if let Some((base, "DESKTOP" | "LAPTOP")) = original.rsplit_once('-') {
        return Some(base);
    }
    suffix
        .bytes()
        .any(|byte| byte.is_ascii_uppercase())
        .then_some(original)
}

/// Whether a note in `format` holds an unfinished git merge: a `<<<<<<<` line,
/// then a `=======` line, then a `>>>>>>>` line, each on a line that is text
/// to every reader of the note rather than code, so markers shown as an
/// example in Markdown fenced code or an AsciiDoc listing are not a merge.
pub fn has_merge_markers(text: &str, format: crate::Format) -> bool {
    let mut stage: u8 = 0;
    for (line, is_text) in crate::linking::text_lines(text, format) {
        if !is_text {
            continue;
        }
        let trimmed = line.trim_end();
        stage = match stage {
            0 if is_marker(trimmed, "<<<<<<<") => 1,
            1 if trimmed == "=======" => 2,
            2 if is_marker(trimmed, ">>>>>>>") => return true,
            other => other,
        };
    }
    false
}

/// Whether a line is a merge marker, alone or followed by a space and a label.
fn is_marker(line: &str, marker: &str) -> bool {
    line.strip_prefix(marker)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// The path a copy kept beside `original` as a note of its own takes:
/// `name (other version).md` at the first attempt, `name (other version 2).md`
/// at the second, and so on.
pub fn kept_name(original: &str, attempt: u32) -> String {
    let label = if attempt <= 1 {
        "other version".to_owned()
    } else {
        format!("other version {attempt}")
    };
    match original
        .rsplit_once('.')
        .filter(|(stem, extension)| !stem.is_empty() && !extension.contains('/'))
    {
        Some((stem, extension)) => format!("{stem} ({label}).{extension}"),
        None => format!("{original} ({label})"),
    }
}

/// The lines of `first` and `second` in order, each kept, removed or added:
/// the common leading and trailing lines are kept, and the middles are
/// matched by their longest common subsequence when the table fits
/// [`COMPARE_CELL_LIMIT`].
pub fn compare(first: &str, second: &str) -> Vec<Line> {
    let before: Vec<&str> = first.lines().collect();
    let after: Vec<&str> = second.lines().collect();
    let leading = before
        .iter()
        .zip(&after)
        .take_while(|(left, right)| left == right)
        .count();
    let trailing = before[leading..]
        .iter()
        .rev()
        .zip(after[leading..].iter().rev())
        .take_while(|(left, right)| left == right)
        .count();
    let removed = &before[leading..before.len() - trailing];
    let added = &after[leading..after.len() - trailing];
    let line = |change: Change, text: &&str| Line {
        change,
        text: (*text).to_owned(),
    };
    let mut lines = Vec::with_capacity(before.len().saturating_add(after.len()));
    lines.extend(
        before[..leading]
            .iter()
            .map(|text| line(Change::Kept, text)),
    );
    lines.extend(middle(removed, added));
    lines.extend(
        before[before.len() - trailing..]
            .iter()
            .map(|text| line(Change::Kept, text)),
    );
    lines
}

/// The differing middles, matched line by line when the table fits.
fn middle(removed: &[&str], added: &[&str]) -> Vec<Line> {
    let line = |change: Change, text: &&str| Line {
        change,
        text: (*text).to_owned(),
    };
    let cells = removed
        .len()
        .saturating_add(1)
        .saturating_mul(added.len().saturating_add(1));
    if cells > COMPARE_CELL_LIMIT {
        return removed
            .iter()
            .map(|text| line(Change::Removed, text))
            .chain(added.iter().map(|text| line(Change::Added, text)))
            .collect();
    }
    // `common[i * width + j]` is the longest common subsequence of
    // `removed[i..]` and `added[j..]`.
    let width = added.len() + 1;
    let mut common = vec![0_u32; cells];
    for i in (0..removed.len()).rev() {
        for j in (0..added.len()).rev() {
            common[i * width + j] = if removed[i] == added[j] {
                common[(i + 1) * width + j + 1] + 1
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }
    let mut lines = Vec::with_capacity(removed.len() + added.len());
    let (mut i, mut j) = (0, 0);
    while i < removed.len() || j < added.len() {
        if i < removed.len() && j < added.len() && removed[i] == added[j] {
            lines.push(line(Change::Kept, &removed[i]));
            i += 1;
            j += 1;
        } else if i < removed.len()
            && (j == added.len() || common[(i + 1) * width + j] >= common[i * width + j + 1])
        {
            lines.push(line(Change::Removed, &removed[i]));
            i += 1;
        } else {
            lines.push(line(Change::Added, &added[j]));
            j += 1;
        }
    }
    lines
}

/// The bytes to append to an ignore file, or `None` when it already names
/// the workspace directory. The caller need not rewrite any existing text.
pub fn ignore_addition(existing: &str) -> Option<&'static str> {
    let is_listed = existing.lines().any(|line| {
        [".mneme", ".mneme/", WORKSPACE_IGNORE_LINE, "/.mneme/"].contains(&line.trim_end())
    });
    if is_listed {
        return None;
    }
    if existing.is_empty() || existing.ends_with('\n') {
        Some("/.mneme\n")
    } else {
        Some("\n/.mneme\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_from_three_tools_name_their_note() {
        let cases = [
            (
                "garden/Beds.sync-conflict-20260501-101010-ABCDEFG.md",
                "garden/Beds.md",
            ),
            ("Beds (Ann's conflicted copy 2026-05-01).md", "Beds.md"),
            (
                "a/Beds (conflicted copy 2026-05-01 101010).adoc",
                "a/Beds.adoc",
            ),
        ];
        for (copy, original) in cases {
            assert_eq!(copy_of(copy).as_deref(), Some(original), "{copy}");
        }
        for path in [
            "Beds.md",
            "Beds (draft).md",
            "Beds.sync-conflict-2026-101010-A.md",
            "Beds.sync-conflict-20260501-101010-.md",
            ".sync-conflict-20260501-101010-ABCDEFG.md",
            "Beds (conflicted copy",
        ] {
            assert_eq!(copy_of(path), None, "{path}");
        }
    }

    #[test]
    fn merge_markers_need_all_three_lines_outside_code() {
        let markdown = crate::Format::Markdown;
        let merged = "# Plan\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> branch\n";
        assert!(has_merge_markers(merged, markdown));
        assert!(!has_merge_markers(
            "# Plan\n<<<<<<< HEAD\nours\n=======\n",
            markdown
        ));
        assert!(!has_merge_markers(
            "Title\n=======\n\nText >>>>>>> more\n",
            markdown
        ));
        let fenced = "```\n<<<<<<< HEAD\na\n=======\nb\n>>>>>>> x\n```\n";
        assert!(!has_merge_markers(fenced, markdown));
    }

    #[test]
    fn merge_markers_follow_the_shared_fence_and_block_rules() {
        let markdown = crate::Format::Markdown;
        let example = "````md\n```\n<<<<<<< HEAD\na\n=======\nb\n>>>>>>> x\n```\n````\n";
        assert!(!has_merge_markers(example, markdown));
        let real = format!("{example}<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> branch\n");
        assert!(has_merge_markers(&real, markdown));
        let asciidoc = crate::Format::AsciiDoc;
        let listing = "----\n<<<<<<< HEAD\na\n....\n=======\nb\n>>>>>>> x\n----\n";
        assert!(!has_merge_markers(listing, asciidoc));
        let after_listing =
            format!("{listing}<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> branch\n");
        assert!(has_merge_markers(&after_listing, asciidoc));
    }

    #[test]
    fn a_comparison_keeps_common_lines_and_orders_changes() {
        let lines = compare("a\nb\nc\nd\n", "a\nx\nc\nd\ne\n");
        let shown: Vec<(Change, &str)> = lines
            .iter()
            .map(|line| (line.change, line.text.as_str()))
            .collect();
        assert_eq!(
            shown,
            vec![
                (Change::Kept, "a"),
                (Change::Removed, "b"),
                (Change::Added, "x"),
                (Change::Kept, "c"),
                (Change::Kept, "d"),
                (Change::Added, "e"),
            ]
        );
        assert!(
            compare("same\n", "same\n")
                .iter()
                .all(|line| line.change == Change::Kept)
        );
    }

    #[test]
    fn a_comparison_over_the_table_bound_replaces_the_middle() {
        let first: String = (0..1_200).map(|n| format!("a{n}\n")).collect();
        let second: String = (0..1_200).map(|n| format!("b{n}\n")).collect();
        let lines = compare(&first, &second);
        assert_eq!(lines.len(), 2_400);
        assert!(
            lines[..1_200]
                .iter()
                .all(|line| line.change == Change::Removed)
        );
        assert!(
            lines[1_200..]
                .iter()
                .all(|line| line.change == Change::Added)
        );
    }

    #[test]
    fn the_workspace_line_is_added_once() {
        assert_eq!(ignore_addition(""), Some("/.mneme\n"));
        assert_eq!(ignore_addition("target\n*.log"), Some("\n/.mneme\n"));
        assert_eq!(ignore_addition("target\n.mneme/\n"), None);
    }

    #[test]
    fn a_kept_copy_is_named_after_its_note() {
        assert_eq!(
            kept_name("garden/Beds.md", 1),
            "garden/Beds (other version).md"
        );
        assert_eq!(kept_name("Beds.adoc", 3), "Beds (other version 3).adoc");
        assert_eq!(kept_name("a.b/Beds", 1), "a.b/Beds (other version)");
    }
}

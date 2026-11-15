//! Table and board views over the vault: which notes a view shows, what it
//! filters on, which properties are its columns, how it sorts and, on a board,
//! which property sorts the notes into lanes.
//!
//! A view is written in a note as a fenced `mneme-view` block of `name: value`
//! lines, so it is versioned, linked and synced like any other note:
//!
//! ```text
//! layout: board
//! from: #project
//! where: status != done
//! columns: due, owner
//! group: status
//! lanes: todo, doing, done
//! sort: -due
//! ```

/// Rows a view shows at most.
pub const VIEW_ROW_LIMIT: usize = 500;
/// Lines a view definition holds at most.
const VIEW_LINE_LIMIT: usize = 64;

/// How a view lays its notes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Table,
    Board,
}

/// Which notes a view starts from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    All,
    /// Notes carrying this tag, lowercase and without `#`.
    Tag(String),
    /// Notes whose path is under this folder.
    Folder(String),
}

/// What a filter asks of one property.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Test {
    Is(String),
    IsNot(String),
    Contains(String),
    Exists,
    Missing,
}

/// One `where:` line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    pub name: String,
    pub test: Test,
}

/// The order of a view's rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sort {
    pub name: String,
    pub is_descending: bool,
}

/// One parsed view definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub layout: Layout,
    pub origin: Origin,
    pub filters: Vec<Filter>,
    /// Property columns after the title; `title`, `path` and `tags` name the
    /// note's own fields.
    pub columns: Vec<String>,
    /// The property a board groups by.
    pub group: Option<String>,
    /// The order of a board's lanes; other values follow by name.
    pub lanes: Vec<String>,
    pub sort: Option<Sort>,
    pub limit: usize,
}

/// One note in a view, with its column values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub note: crate::vault::NoteSummary,
    pub cells: Vec<String>,
}

/// One lane of a board: the group value and its notes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lane {
    /// The group value; empty for notes without it.
    pub value: String,
    pub rows: Vec<Row>,
}

/// What a view shows: its columns, and its rows or its lanes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub columns: Vec<String>,
    /// The rows of a table, in order. Empty for a board.
    pub rows: Vec<Row>,
    /// The lanes of a board, in order. Empty for a table.
    pub lanes: Vec<Lane>,
    /// Notes that matched before the row limit.
    pub total: usize,
}

/// Parse a view definition. Unknown names and malformed lines are errors, so
/// a typo never silently widens a view.
pub fn parse(text: &str) -> Result<View, String> {
    let mut view = View {
        layout: Layout::Table,
        origin: Origin::All,
        filters: Vec::new(),
        columns: Vec::new(),
        group: None,
        lanes: Vec::new(),
        sort: None,
        limit: VIEW_ROW_LIMIT,
    };
    for (number, line) in text.lines().enumerate().take(VIEW_LINE_LIMIT) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') && !line.starts_with("#!") {
            continue;
        }
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| format!("line {}: expected `name: value`", number.saturating_add(1)))?;
        view = apply_line(view, name.trim(), value.trim())
            .map_err(|error| format!("line {}: {error}", number.saturating_add(1)))?;
    }
    if view.layout == Layout::Board && view.group.is_none() {
        return Err("a board needs `group:`".to_owned());
    }
    Ok(view)
}

fn list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

fn apply_line(view: View, name: &str, value: &str) -> Result<View, String> {
    match name.to_ascii_lowercase().as_str() {
        "layout" => match value.to_ascii_lowercase().as_str() {
            "table" => Ok(View {
                layout: Layout::Table,
                ..view
            }),
            "board" => Ok(View {
                layout: Layout::Board,
                ..view
            }),
            other => Err(format!("unknown layout `{other}`")),
        },
        "from" => Ok(View {
            origin: origin(value),
            ..view
        }),
        "where" => {
            let mut filters = view.filters;
            filters.push(filter(value)?);
            Ok(View { filters, ..view })
        }
        "columns" => Ok(View {
            columns: list(value),
            ..view
        }),
        "group" => Ok(View {
            group: Some(value.to_owned()).filter(|group| !group.is_empty()),
            ..view
        }),
        "lanes" => Ok(View {
            lanes: list(value),
            ..view
        }),
        "sort" => Ok(View {
            sort: sort(value),
            ..view
        }),
        "limit" => value
            .parse::<usize>()
            .ok()
            .filter(|limit| (1..=VIEW_ROW_LIMIT).contains(limit))
            .map(|limit| View { limit, ..view })
            .ok_or_else(|| format!("limit must be 1 to {VIEW_ROW_LIMIT}")),
        other => Err(format!("unknown setting `{other}`")),
    }
}

fn origin(value: &str) -> Origin {
    let value = value.trim();
    if let Some(tag) = value.strip_prefix('#') {
        return Origin::Tag(tag.trim().to_lowercase());
    }
    if value.is_empty() || value.eq_ignore_ascii_case("all") {
        return Origin::All;
    }
    Origin::Folder(value.trim_matches('/').to_owned())
}

fn filter(value: &str) -> Result<Filter, String> {
    let named = |name: &str, test: Test| {
        let name = name.trim();
        if name.is_empty() {
            return Err("a filter needs a property name".to_owned());
        }
        Ok(Filter {
            name: name.to_owned(),
            test,
        })
    };
    if let Some((name, wanted)) = value.split_once("!=") {
        return named(name, Test::IsNot(wanted.trim().to_owned()));
    }
    if let Some((name, wanted)) = value.split_once('=') {
        return named(name, Test::Is(wanted.trim().to_owned()));
    }
    if let Some((name, wanted)) = value.split_once('~') {
        return named(name, Test::Contains(wanted.trim().to_lowercase()));
    }
    if let Some(name) = value.strip_suffix(" exists") {
        return named(name, Test::Exists);
    }
    if let Some(name) = value.strip_suffix(" missing") {
        return named(name, Test::Missing);
    }
    Err(format!("cannot read the filter `{value}`"))
}

fn sort(value: &str) -> Option<Sort> {
    let value = value.trim();
    let (name, is_descending) = match value.strip_prefix('-') {
        Some(name) => (name.trim(), true),
        None => (value, false),
    };
    (!name.is_empty()).then(|| Sort {
        name: name.to_owned(),
        is_descending,
    })
}

/// The value of column or property `name` for one note.
fn cell(index: &crate::vault::NoteIndex, note: &crate::vault::NoteSummary, name: &str) -> String {
    match name.to_ascii_lowercase().as_str() {
        "title" => note.title.clone(),
        "path" => note.path.clone(),
        "tags" => index.note_tags(note.document).join(", "),
        _ => crate::vault::properties::value_of(index.properties(note.document), name)
            .map(|property| property.value.clone())
            .unwrap_or_default(),
    }
}

fn passes(
    index: &crate::vault::NoteIndex,
    note: &crate::vault::NoteSummary,
    filter: &Filter,
) -> bool {
    let value = cell(index, note, &filter.name);
    match &filter.test {
        Test::Is(wanted) => value.eq_ignore_ascii_case(wanted),
        Test::IsNot(wanted) => !value.eq_ignore_ascii_case(wanted),
        Test::Contains(wanted) => value.to_lowercase().contains(wanted.as_str()),
        Test::Exists => !value.is_empty(),
        Test::Missing => value.is_empty(),
    }
}

fn starts_here(
    index: &crate::vault::NoteIndex,
    note: &crate::vault::NoteSummary,
    origin: &Origin,
) -> bool {
    match origin {
        Origin::All => true,
        Origin::Tag(tag) => index.note_tags(note.document).iter().any(|own| own == tag),
        Origin::Folder(folder) => note
            .path
            .strip_prefix(folder.as_str())
            .is_some_and(|rest| rest.starts_with('/')),
    }
}

/// Order two values: numbers by value, other text without letter case, and
/// empty values last whichever the direction.
fn compare(left: &str, right: &str, is_descending: bool) -> std::cmp::Ordering {
    match (left.is_empty(), right.is_empty()) {
        (true, true) => return std::cmp::Ordering::Equal,
        (true, false) => return std::cmp::Ordering::Greater,
        (false, true) => return std::cmp::Ordering::Less,
        (false, false) => {}
    }
    let order = match (left.parse::<f64>(), right.parse::<f64>()) {
        (Ok(left), Ok(right)) => left.total_cmp(&right),
        (Ok(_) | Err(_), Ok(_) | Err(_)) => left.to_lowercase().cmp(&right.to_lowercase()),
    };
    if is_descending {
        order.reverse()
    } else {
        order
    }
}

/// Run `view` over `index`.
pub fn run(index: &crate::vault::NoteIndex, view: &View) -> Shown {
    let mut matched: Vec<&crate::vault::NoteSummary> = index
        .notes()
        .filter(|note| !crate::linking::is_archived_path(&note.path))
        .filter(|note| !crate::vault::templates::is_path(&note.path))
        .filter(|note| starts_here(index, note, &view.origin))
        .filter(|note| {
            view.filters
                .iter()
                .all(|filter| passes(index, note, filter))
        })
        .collect();
    let total = matched.len();
    if let Some(sort) = &view.sort {
        matched.sort_by(|left, right| {
            compare(
                &cell(index, left, &sort.name),
                &cell(index, right, &sort.name),
                sort.is_descending,
            )
        });
    }
    matched.truncate(view.limit);
    let rows: Vec<Row> = matched
        .into_iter()
        .map(|note| Row {
            note: note.clone(),
            cells: view
                .columns
                .iter()
                .map(|column| cell(index, note, column))
                .collect(),
        })
        .collect();
    let lanes = match (view.layout, view.group.as_deref()) {
        (Layout::Board, Some(group)) => lanes(index, rows, group, &view.lanes),
        (Layout::Board, None) | (Layout::Table, _) => {
            return Shown {
                columns: view.columns.clone(),
                rows,
                lanes: Vec::new(),
                total,
            };
        }
    };
    Shown {
        columns: view.columns.clone(),
        rows: Vec::new(),
        lanes,
        total,
    }
}

/// Sort rows into lanes by `group`: the named lanes first in their order,
/// then other values by name, then notes without the value.
fn lanes(
    index: &crate::vault::NoteIndex,
    rows: Vec<Row>,
    group: &str,
    named: &[String],
) -> Vec<Lane> {
    let keyed: Vec<(String, String, Row)> = rows
        .into_iter()
        .map(|row| {
            let value = cell(index, &row.note, group);
            (value.to_lowercase(), value, row)
        })
        .collect();
    let mut others: Vec<&str> = keyed
        .iter()
        .map(|(key, _, _)| key.as_str())
        .filter(|key| !key.is_empty() && !named.iter().any(|value| value.to_lowercase() == *key))
        .collect();
    others.sort_unstable();
    others.dedup();
    let has_unset = keyed.iter().any(|(key, _, _)| key.is_empty());
    let order: Vec<(String, Option<String>)> = named
        .iter()
        .map(|value| (value.to_lowercase(), Some(value.clone())))
        .chain(others.into_iter().map(|key| (key.to_owned(), None)))
        .chain(has_unset.then(|| (String::new(), Some(String::new()))))
        .collect();
    order
        .into_iter()
        .map(|(key, label)| {
            let members: Vec<&(String, String, Row)> =
                keyed.iter().filter(|(own, _, _)| *own == key).collect();
            Lane {
                value: label
                    .or_else(|| members.first().map(|(_, value, _)| value.clone()))
                    .unwrap_or_default(),
                rows: members.into_iter().map(|(_, _, row)| row.clone()).collect(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault() -> crate::vault::NoteIndex {
        crate::vault::tests::index(vec![
            crate::vault::tests::markdown_note(
                1,
                "Beds",
                "---\nstatus: doing\ndue: 2026-05-03\n---\n#garden\n",
            ),
            crate::vault::tests::markdown_note(
                2,
                "Seeds",
                "---\nstatus: todo\ndue: 2026-04-10\n---\n#garden\n",
            ),
            crate::vault::tests::markdown_note(3, "Paths", "---\nstatus: Done\n---\n#garden\n"),
            crate::vault::tests::markdown_note(4, "Fence", "---\ndue: 2026-05-01\n---\n#garden\n"),
            crate::vault::tests::markdown_note(5, "Taxes", "---\nstatus: todo\n---\nNot tagged.\n"),
        ])
    }

    fn titles(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.note.title.as_str()).collect()
    }

    #[test]
    fn a_table_filters_sorts_and_fills_its_columns() {
        let view = parse("from: #garden\nwhere: status != done\ncolumns: status, due\nsort: due\n")
            .expect("view");
        let shown = run(&vault(), &view);
        assert_eq!(shown.total, 3);
        assert_eq!(titles(&shown.rows), vec!["Seeds", "Fence", "Beds"]);
        let fence = shown.rows.get(1).expect("fence");
        assert_eq!(fence.cells, vec![String::new(), "2026-05-01".to_owned()]);
        let reversed = run(
            &vault(),
            &parse("from: #garden\nsort: -due\nlimit: 2").expect("view"),
        );
        assert_eq!(
            titles(&reversed.rows),
            vec!["Beds", "Fence"],
            "empty values sort last"
        );
        assert_eq!(reversed.total, 4);
    }

    #[test]
    fn a_board_orders_named_lanes_then_others_then_unset() {
        let view = parse("layout: board\nfrom: all\ngroup: status\nlanes: todo, doing, blocked\n")
            .expect("view");
        let shown = run(&vault(), &view);
        let lanes: Vec<(&str, Vec<&str>)> = shown
            .lanes
            .iter()
            .map(|lane| (lane.value.as_str(), titles(&lane.rows)))
            .collect();
        assert_eq!(
            lanes,
            vec![
                ("todo", vec!["Seeds", "Taxes"]),
                ("doing", vec!["Beds"]),
                ("blocked", vec![]),
                ("Done", vec!["Paths"]),
                ("", vec!["Fence"]),
            ]
        );
    }

    #[test]
    fn a_malformed_view_is_refused_with_its_line() {
        assert_eq!(
            parse("layout: board\n").map(|_| ()),
            Err("a board needs `group:`".to_owned())
        );
        assert_eq!(
            parse("from: all\ncolumn: status\n").map(|_| ()),
            Err("line 2: unknown setting `column`".to_owned())
        );
        assert_eq!(
            parse("where: status\n").map(|_| ()),
            Err("line 1: cannot read the filter `status`".to_owned())
        );
    }
}

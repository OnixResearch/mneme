//! Table, board and task views over the vault: which notes a view shows, what
//! it filters on, which properties are its columns, and how it sorts or groups.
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
//!
//! `layout: plugin` with `plugin: <name>` hands the view's rows to an installed
//! plugin, which returns the Markdown the window shows in its place.

pub mod formula;

/// Rows a view shows at most.
pub const VIEW_ROW_LIMIT: usize = 500;
/// Notes inspected by one view at most.
pub const VIEW_SCAN_LIMIT: usize = 10_000;
/// Source bytes the task view scans before reporting incomplete coverage.
const TASK_SOURCE_LIMIT: usize = 4 * 1024 * 1024;
/// Columns accepted by a view definition.
const VIEW_COLUMN_LIMIT: usize = 32;
/// Lines a view definition holds at most.
const VIEW_LINE_LIMIT: usize = 64;

/// How a view lays its notes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Table,
    Board,
    Tasks,
    List,
    Gallery,
    Calendar,
    /// Rows laid out by the plugin the view names.
    Plugin,
}

/// A compiled formula column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormulaColumn {
    pub name: String,
    pub program: crate::listing::query::formula::Program,
}

/// The operation performed over notes named by one relation property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RollupOperation {
    Count,
    Sum,
    Min,
    Max,
}

/// A bounded aggregation over a relation property.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rollup {
    /// The result column name, conventionally `relation.operation`.
    pub name: String,
    pub relation: String,
    pub operation: RollupOperation,
    pub property: String,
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
    /// Compiled expressions keyed by their output column names.
    pub formulas: Vec<FormulaColumn>,
    /// Relation aggregations keyed by their output column names.
    pub rollups: Vec<Rollup>,
    /// The pinned image property used by gallery cards.
    pub cover: Option<String>,
    /// The date property used by a calendar.
    pub date: Option<String>,
    /// Calendar month in `YYYY-MM` form.
    pub month: Option<String>,
    /// The plugin that lays the rows out, by name.
    pub plugin: Option<String>,
}

/// One note in a view, with its column values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub note: crate::vault::NoteSummary,
    pub cells: Vec<String>,
    /// Gallery cover target, when a `cover:` property is configured.
    pub cover: Option<String>,
}

/// One day in a calendar grid; leading and trailing cells have no date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarDay {
    pub date: Option<String>,
    pub day: Option<u8>,
    pub rows: Vec<Row>,
}

/// One task row tied to the note and source line it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskRow {
    pub note: crate::vault::NoteSummary,
    pub item: crate::editing::tasks::Item,
}

/// The four date groups in an agenda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgendaKind {
    Overdue,
    Today,
    Upcoming,
    Undated,
}

impl AgendaKind {
    /// The visible heading for this group.
    pub fn label(self) -> &'static str {
        match self {
            AgendaKind::Overdue => "Overdue",
            AgendaKind::Today => "Today",
            AgendaKind::Upcoming => "Upcoming",
            AgendaKind::Undated => "Undated",
        }
    }
}

/// Open tasks placed in one agenda group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgendaGroup {
    pub kind: AgendaKind,
    pub items: Vec<TaskRow>,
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
    /// Checklist items for a task view, in source order. Empty otherwise.
    pub tasks: Vec<TaskRow>,
    /// Notes that matched before the row limit, or task rows before their limit.
    pub total: usize,
    /// Why this result may not include every matching note or relation.
    pub incomplete: Option<String>,
    /// Month-grid days in display order, when this is a calendar.
    pub calendar: Vec<CalendarDay>,
}

/// Parse a view definition. Unknown names and malformed lines are errors, so
/// a typo never silently widens a view.
pub fn parse(text: &str) -> Result<View, String> {
    if text.lines().count() > VIEW_LINE_LIMIT {
        return Err(format!(
            "a view can contain at most {VIEW_LINE_LIMIT} lines"
        ));
    }
    let mut view = View {
        layout: Layout::Table,
        origin: Origin::All,
        filters: Vec::new(),
        columns: Vec::new(),
        group: None,
        lanes: Vec::new(),
        sort: None,
        limit: VIEW_ROW_LIMIT,
        formulas: Vec::new(),
        rollups: Vec::new(),
        cover: None,
        date: None,
        month: None,
        plugin: None,
    };
    for (number, line) in text.lines().enumerate() {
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
    if view.columns.len() > VIEW_COLUMN_LIMIT {
        return Err(format!(
            "a view can have at most {VIEW_COLUMN_LIMIT} columns"
        ));
    }
    if view.formulas.len().saturating_add(view.rollups.len()) > VIEW_COLUMN_LIMIT {
        return Err(format!(
            "a view can define at most {VIEW_COLUMN_LIMIT} computed columns"
        ));
    }
    if view.layout == Layout::Board && view.group.is_none() {
        return Err("a board needs `group:`".to_owned());
    }
    if view.layout == Layout::Calendar && view.date.is_none() {
        return Err("a calendar needs `date:` naming a property".to_owned());
    }
    if view.layout == Layout::Calendar && view.month.is_none() {
        return Err("a calendar needs `month: YYYY-MM`".to_owned());
    }
    if (view.layout == Layout::Plugin) != view.plugin.is_some() {
        return Err(
            "a plugin layout needs `plugin:`, and `plugin:` needs `layout: plugin`".to_owned(),
        );
    }
    if view.layout == Layout::Tasks
        && view
            .group
            .as_deref()
            .is_some_and(|group| !group.eq_ignore_ascii_case("agenda"))
    {
        return Err("a task view only supports `group: agenda`".to_owned());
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
        "layout" => apply_layout(view, value),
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
        "formula" => apply_formula_column(view, value),
        "rollup" => apply_rollup_column(view, value),
        "cover" => Ok(View {
            cover: Some(value.to_owned()).filter(|name| !name.is_empty()),
            ..view
        }),
        "date" => Ok(View {
            date: Some(value.to_owned()).filter(|name| !name.is_empty()),
            ..view
        }),
        "plugin" => Ok(View {
            plugin: Some(value.to_owned()).filter(|name| !name.is_empty()),
            ..view
        }),
        "month" => {
            if !is_valid_month(value) {
                return Err("month must be a real month in YYYY-MM form".to_owned());
            }
            Ok(View {
                month: Some(value.to_owned()),
                ..view
            })
        }
        "limit" => value
            .parse::<usize>()
            .ok()
            .filter(|limit| (1..=VIEW_ROW_LIMIT).contains(limit))
            .map(|limit| View { limit, ..view })
            .ok_or_else(|| format!("limit must be 1 to {VIEW_ROW_LIMIT}")),
        other => Err(format!("unknown setting `{other}`")),
    }
}

fn apply_layout(view: View, value: &str) -> Result<View, String> {
    let layout = match value.to_ascii_lowercase().as_str() {
        "table" => Layout::Table,
        "board" => Layout::Board,
        "tasks" => Layout::Tasks,
        "list" => Layout::List,
        "gallery" => Layout::Gallery,
        "calendar" => Layout::Calendar,
        "plugin" => Layout::Plugin,
        other => return Err(format!("unknown layout `{other}`")),
    };
    Ok(View { layout, ..view })
}

fn apply_formula_column(view: View, value: &str) -> Result<View, String> {
    let formula = formula_column(value)?;
    if view
        .formulas
        .iter()
        .any(|known| known.name.eq_ignore_ascii_case(&formula.name))
    {
        return Err(format!(
            "formula column `{}` is already defined",
            formula.name
        ));
    }
    let mut formulas = view.formulas;
    formulas.push(formula);
    Ok(View { formulas, ..view })
}

fn apply_rollup_column(view: View, value: &str) -> Result<View, String> {
    let rollup = rollup(value)?;
    if view
        .rollups
        .iter()
        .any(|known| known.name.eq_ignore_ascii_case(&rollup.name))
    {
        return Err(format!(
            "rollup column `{}` is already defined",
            rollup.name
        ));
    }
    let mut rollups = view.rollups;
    rollups.push(rollup);
    Ok(View { rollups, ..view })
}

fn formula_column(value: &str) -> Result<FormulaColumn, String> {
    let (name, expression) = value
        .split_once('=')
        .ok_or_else(|| "a formula needs `name = expression`".to_owned())?;
    let name = name.trim();
    if !is_valid_column_name(name) {
        return Err("a formula needs a property-style column name".to_owned());
    }
    let program = crate::listing::query::formula::compile(expression.trim())?;
    Ok(FormulaColumn {
        name: name.to_owned(),
        program,
    })
}

fn rollup(value: &str) -> Result<Rollup, String> {
    let (name, property) = value
        .split_once('=')
        .ok_or_else(|| "a rollup needs `relation.operation = property`".to_owned())?;
    let name = name.trim();
    let property = property.trim();
    let (relation, operation) = name
        .split_once('.')
        .ok_or_else(|| "a rollup column needs relation.operation".to_owned())?;
    let (relation, property) = (relation.trim(), property.trim());
    if !is_valid_column_name(relation) || !is_valid_column_name(property) {
        return Err("a rollup needs valid relation and property names".to_owned());
    }
    if property.is_empty() {
        return Err("a rollup needs a related property name".to_owned());
    }
    let operation = match operation.trim().to_ascii_lowercase().as_str() {
        "count" => RollupOperation::Count,
        "sum" => RollupOperation::Sum,
        "min" => RollupOperation::Min,
        "max" => RollupOperation::Max,
        other => return Err(format!("unknown rollup operation `{other}`")),
    };
    Ok(Rollup {
        name: name.to_owned(),
        relation: relation.to_owned(),
        operation,
        property: property.to_owned(),
    })
}

fn is_valid_column_name(name: &str) -> bool {
    name.chars().next().is_some_and(char::is_alphanumeric)
        && name
            .chars()
            .all(|character| character.is_alphanumeric() || matches!(character, '-' | '_' | ' '))
}

fn is_valid_month(month: &str) -> bool {
    month.len() == 7
        && month.as_bytes().get(4) == Some(&b'-')
        && crate::vault::properties::validate(
            &format!("{month}-01"),
            crate::vault::properties::Kind::Date,
        )
        .is_ok()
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

fn view_cell(
    index: &crate::vault::NoteIndex,
    note: &crate::vault::NoteSummary,
    view: &View,
    name: &str,
) -> Result<String, String> {
    if let Some(formula) = view
        .formulas
        .iter()
        .find(|formula| formula.name.eq_ignore_ascii_case(name))
    {
        return crate::listing::query::formula::evaluate(
            &formula.program,
            index.properties(note.document),
        );
    }
    if let Some(rollup) = view
        .rollups
        .iter()
        .find(|rollup| rollup.name.eq_ignore_ascii_case(name))
    {
        return rollup_cell(index, note, rollup);
    }
    Ok(cell(index, note, name))
}

fn rollup_cell(
    index: &crate::vault::NoteIndex,
    note: &crate::vault::NoteSummary,
    rollup: &Rollup,
) -> Result<String, String> {
    let Some(relation) =
        crate::vault::properties::value_of(index.properties(note.document), &rollup.relation)
    else {
        return Ok(if rollup.operation == RollupOperation::Count {
            "0".to_owned()
        } else {
            String::new()
        });
    };
    let targets = crate::vault::properties::links(&relation.value)?;
    let mut documents = std::collections::BTreeSet::new();
    for target in targets {
        match index.resolve(&target) {
            crate::linking::Resolution::Resolved(document) => {
                documents.insert(document);
            }
            crate::linking::Resolution::Unresolved => {
                return Err(format!("relation target `{target}` is not in this vault"));
            }
            crate::linking::Resolution::Ambiguous => {
                return Err(format!("relation target `{target}` is ambiguous"));
            }
        }
    }
    if rollup.operation == RollupOperation::Count {
        return Ok(documents.len().to_string());
    }
    let mut values = Vec::with_capacity(documents.len());
    for document in documents {
        let Some(property) =
            crate::vault::properties::value_of(index.properties(document), &rollup.property)
        else {
            continue;
        };
        let value = property
            .value
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .ok_or_else(|| {
                format!(
                    "related property `{}` is not a finite number",
                    rollup.property
                )
            })?;
        values.push(value);
    }
    if values.is_empty() {
        return Ok(String::new());
    }
    let result = match rollup.operation {
        RollupOperation::Count => 0.0,
        RollupOperation::Sum => values.iter().sum(),
        RollupOperation::Min => values.into_iter().fold(f64::INFINITY, f64::min),
        RollupOperation::Max => values.into_iter().fold(f64::NEG_INFINITY, f64::max),
    };
    if result.is_finite() {
        Ok(result.to_string())
    } else {
        Err("relation rollup produced a non-finite number".to_owned())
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
    let (matched, reasons) = matching_summaries(index, view);
    match view.layout {
        Layout::Tasks => task_rows(index, &matched, view, reasons),
        Layout::Calendar => calendar(index, &matched, view, reasons),
        Layout::Table | Layout::Board | Layout::List | Layout::Gallery | Layout::Plugin => {
            row_layout(index, matched, view, reasons)
        }
    }
}

fn matching_summaries<'a>(
    index: &'a crate::vault::NoteIndex,
    view: &View,
) -> (Vec<&'a crate::vault::NoteSummary>, Vec<String>) {
    let candidates: Vec<&crate::vault::NoteSummary> = index.notes().take(VIEW_SCAN_LIMIT).collect();
    let has_more_notes = index.is_truncated() || index.total() > candidates.len();
    let mut reasons = Vec::with_capacity(4);
    if has_more_notes {
        if index.total() > candidates.len() {
            reasons.push(format!(
                "scanned {} of {} indexed notes",
                candidates.len(),
                index.total()
            ));
        }
        if index.is_truncated() {
            reasons.push("the vault index is truncated".to_owned());
        }
    }
    let mut matched: Vec<&crate::vault::NoteSummary> = candidates
        .into_iter()
        .filter(|note| !crate::linking::is_archived_path(&note.path))
        .filter(|note| !crate::vault::templates::is_path(&note.path))
        .filter(|note| starts_here(index, note, &view.origin))
        .filter(|note| {
            view.filters
                .iter()
                .all(|filter| passes(index, note, filter))
        })
        .collect();
    if let Some(sort) = &view.sort {
        matched.sort_by(|left, right| {
            compare(
                &view_cell(index, left, view, &sort.name)
                    .unwrap_or_else(|error| format!("# Error: {error}")),
                &view_cell(index, right, view, &sort.name)
                    .unwrap_or_else(|error| format!("# Error: {error}")),
                sort.is_descending,
            )
        });
    }
    (matched, reasons)
}

fn row_layout(
    index: &crate::vault::NoteIndex,
    mut matched: Vec<&crate::vault::NoteSummary>,
    view: &View,
    mut reasons: Vec<String>,
) -> Shown {
    let total = matched.len();
    if total > view.limit {
        reasons.push(format!(
            "showing the first {} of {total} matching notes",
            view.limit
        ));
    }
    matched.truncate(view.limit);
    let (rows, has_cell_errors) = rows(index, &matched, view);
    if has_cell_errors {
        reasons.push("one or more formula or relation cells could not be evaluated".to_owned());
    }
    let incomplete = incomplete(reasons);
    match (view.layout, view.group.as_deref()) {
        (Layout::Board, Some(group)) => Shown {
            columns: view.columns.clone(),
            rows: Vec::new(),
            lanes: lanes(index, rows, group, &view.lanes),
            tasks: Vec::new(),
            total,
            incomplete,
            calendar: Vec::new(),
        },
        (Layout::Board, None)
        | (Layout::Table, _)
        | (Layout::Tasks, _)
        | (Layout::List, _)
        | (Layout::Gallery, _)
        | (Layout::Calendar, _)
        | (Layout::Plugin, _) => Shown {
            columns: view.columns.clone(),
            rows,
            lanes: Vec::new(),
            tasks: Vec::new(),
            total,
            incomplete,
            calendar: Vec::new(),
        },
    }
}

fn rows(
    index: &crate::vault::NoteIndex,
    notes: &[&crate::vault::NoteSummary],
    view: &View,
) -> (Vec<Row>, bool) {
    let mut rows = Vec::with_capacity(notes.len());
    let mut has_errors = false;
    for note in notes {
        let mut cells = Vec::with_capacity(view.columns.len());
        for column in &view.columns {
            match view_cell(index, note, view, column) {
                Ok(value) => cells.push(value),
                Err(error) => {
                    has_errors = true;
                    cells.push(format!("# Error: {error}"));
                }
            }
        }
        let cover = view.cover.as_deref().and_then(|name| {
            crate::vault::properties::value_of(index.properties(note.document), name)
                .map(|property| property.value.clone())
        });
        rows.push(Row {
            note: (*note).clone(),
            cells,
            cover,
        });
    }
    (rows, has_errors)
}

fn calendar(
    index: &crate::vault::NoteIndex,
    notes: &[&crate::vault::NoteSummary],
    view: &View,
    mut reasons: Vec<String>,
) -> Shown {
    let month = view.month.as_deref().unwrap_or_default();
    let Some((days, leading)) = month_shape(month) else {
        return Shown {
            columns: view.columns.clone(),
            rows: Vec::new(),
            lanes: Vec::new(),
            tasks: Vec::new(),
            total: 0,
            incomplete: Some("calendar month is invalid".to_owned()),
            calendar: Vec::new(),
        };
    };
    let (groups, total, invalid_dates) = calendar_rows(index, notes, view, month, days);
    if invalid_dates > 0 {
        reasons.push(format!(
            "{invalid_dates} matching notes have no valid calendar date"
        ));
    }
    if total > view.limit {
        reasons.push(format!(
            "showing the first {} of {total} calendar notes",
            view.limit
        ));
    }
    let (calendar, has_cell_errors) = calendar_grid(month, days, leading, groups);
    if has_cell_errors {
        reasons.push("one or more formula or relation cells could not be evaluated".to_owned());
    }
    Shown {
        columns: view.columns.clone(),
        rows: Vec::new(),
        lanes: Vec::new(),
        tasks: Vec::new(),
        total,
        incomplete: incomplete(reasons),
        calendar,
    }
}

fn calendar_rows(
    index: &crate::vault::NoteIndex,
    notes: &[&crate::vault::NoteSummary],
    view: &View,
    month: &str,
    days: usize,
) -> (Vec<Vec<Row>>, usize, usize) {
    let mut groups: Vec<Vec<Row>> = (0..days).map(|_| Vec::new()).collect();
    let (mut total, mut invalid_dates) = (0usize, 0usize);
    for note in notes {
        let Some(property) = view.date.as_deref().and_then(|name| {
            crate::vault::properties::value_of(index.properties(note.document), name)
        }) else {
            invalid_dates = invalid_dates.saturating_add(1);
            continue;
        };
        let Some((event_month, day)) = date_parts(&property.value) else {
            invalid_dates = invalid_dates.saturating_add(1);
            continue;
        };
        if event_month != month {
            continue;
        }
        total = total.saturating_add(1);
        if total <= view.limit
            && let (row, _) = row(index, note, view)
            && let Some(group) = day
                .checked_sub(1)
                .and_then(|position| usize::try_from(position).ok())
                .and_then(|position| groups.get_mut(position))
        {
            group.push(row);
        }
    }
    (groups, total, invalid_dates)
}

fn calendar_grid(
    month: &str,
    days: usize,
    leading: usize,
    groups: Vec<Vec<Row>>,
) -> (Vec<CalendarDay>, bool) {
    let week_count = leading.saturating_add(days).saturating_add(6) / 7;
    let cell_count = week_count.saturating_mul(7);
    let mut calendar = Vec::with_capacity(cell_count);
    let mut has_cell_errors = false;
    for position in 0..cell_count {
        let day_index = position.checked_sub(leading);
        let day = day_index
            .filter(|day| *day < days)
            .and_then(|day| u8::try_from(day.saturating_add(1)).ok());
        let rows = day
            .and_then(|day| groups.get(usize::from(day.saturating_sub(1))))
            .cloned()
            .unwrap_or_default();
        if rows
            .iter()
            .any(|row| row.cells.iter().any(|cell| cell.starts_with("# Error:")))
        {
            has_cell_errors = true;
        }
        let date = day.map(|day| format!("{month}-{day:02}"));
        calendar.push(CalendarDay { date, day, rows });
    }
    (calendar, has_cell_errors)
}

fn row(
    index: &crate::vault::NoteIndex,
    note: &crate::vault::NoteSummary,
    view: &View,
) -> (Row, bool) {
    let (mut values, mut has_errors) = (Vec::with_capacity(view.columns.len()), false);
    for column in &view.columns {
        match view_cell(index, note, view, column) {
            Ok(value) => values.push(value),
            Err(error) => {
                has_errors = true;
                values.push(format!("# Error: {error}"));
            }
        }
    }
    let cover = view.cover.as_deref().and_then(|name| {
        crate::vault::properties::value_of(index.properties(note.document), name)
            .map(|property| property.value.clone())
    });
    (
        Row {
            note: note.clone(),
            cells: values,
            cover,
        },
        has_errors,
    )
}

fn date_parts(value: &str) -> Option<(&str, u32)> {
    crate::vault::properties::validate(value, crate::vault::properties::Kind::Date).ok()?;
    let month = value.get(..7)?;
    let day = value.get(8..10)?.parse::<u32>().ok()?;
    Some((month, day))
}

fn month_shape(month: &str) -> Option<(usize, usize)> {
    if !is_valid_month(month) {
        return None;
    }
    let year = month.get(..4)?.parse::<u32>().ok()?;
    let month_number = month.get(5..7)?.parse::<u32>().ok()?;
    let days = match month_number {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 400 == 0 || year % 4 == 0 && year % 100 != 0 => 29,
        2 => 28,
        _ => return None,
    };
    let leading = weekday_monday(year, month_number, 1)?;
    Some((days, leading))
}

fn weekday_monday(year: u32, month: u32, day: u32) -> Option<usize> {
    let mut year = i64::from(year);
    year -= i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let shifted_month = i64::from(month) + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    usize::try_from((era * 146_097 + day_of_era + 2).rem_euclid(7)).ok()
}

fn incomplete(reasons: Vec<String>) -> Option<String> {
    (!reasons.is_empty()).then(|| reasons.join("; "))
}

fn task_rows(
    index: &crate::vault::NoteIndex,
    notes: &[&crate::vault::NoteSummary],
    view: &View,
    mut reasons: Vec<String>,
) -> Shown {
    let mut tasks = Vec::with_capacity(view.limit);
    let mut total = 0usize;
    let mut source_bytes = 0usize;
    let mut is_limited = false;
    for note in notes {
        let Some(source) = index.source(note.document) else {
            continue;
        };
        if source.len() > TASK_SOURCE_LIMIT.saturating_sub(source_bytes) {
            is_limited = true;
            break;
        }
        source_bytes = source_bytes.saturating_add(source.len());
        let format = crate::Format::of_path(&note.path);
        for item in crate::editing::tasks::items(source, format) {
            total = total.saturating_add(1);
            if tasks.len() < view.limit {
                tasks.push(TaskRow {
                    note: (*note).clone(),
                    item,
                });
            }
            if total > view.limit {
                is_limited = true;
                break;
            }
        }
        if is_limited {
            break;
        }
    }
    if is_limited {
        reasons.push(format!("task scan stopped after {total} observed tasks"));
    }
    if total > view.limit {
        reasons.push(format!(
            "showing the first {} of at least {total} tasks",
            view.limit
        ));
    }
    Shown {
        columns: view.columns.clone(),
        rows: Vec::new(),
        lanes: Vec::new(),
        tasks,
        total,
        incomplete: incomplete(reasons),
        calendar: Vec::new(),
    }
}

/// Group open task rows by their first due, scheduled or start date.
pub fn agenda(tasks: &[TaskRow], today: &str) -> Result<Vec<AgendaGroup>, String> {
    let today = crate::editing::tasks::parse_date(today)
        .ok_or_else(|| "the agenda needs today's date as YYYY-MM-DD".to_owned())?;
    let mut groups = vec![
        AgendaGroup {
            kind: AgendaKind::Overdue,
            items: Vec::new(),
        },
        AgendaGroup {
            kind: AgendaKind::Today,
            items: Vec::new(),
        },
        AgendaGroup {
            kind: AgendaKind::Upcoming,
            items: Vec::new(),
        },
        AgendaGroup {
            kind: AgendaKind::Undated,
            items: Vec::new(),
        },
    ];
    for task in tasks.iter().filter(|task| !task.item.is_done) {
        let position = match agenda_date(&task.item) {
            Some(date) if date < today.as_str() => 0,
            Some(date) if date == today.as_str() => 1,
            Some(_) => 2,
            None => 3,
        };
        if let Some(group) = groups.get_mut(position) {
            group.items.push(task.clone());
        }
    }
    for group in &mut groups {
        group
            .items
            .sort_by(|left, right| agenda_date(&left.item).cmp(&agenda_date(&right.item)));
    }
    Ok(groups)
}

fn agenda_date(item: &crate::editing::tasks::Item) -> Option<&str> {
    item.due
        .as_deref()
        .or(item.scheduled.as_deref())
        .or(item.start.as_deref())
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
    fn a_task_view_lists_items_and_groups_open_rows_by_date() {
        let index = crate::vault::tests::index(vec![
            crate::vault::tests::markdown_note(
                1,
                "Alpha",
                "---\nstatus: active\n---\n#work\n* [ ] late 📅 2026-05-01\n* [ ] planned ⏳ 2026-05-12\n* [ ] today 📅 2026-05-10\n* [ ] undated\n* [x] closed 📅 2026-05-01\n",
            ),
            crate::vault::tests::markdown_note(
                2,
                "Other",
                "---\nstatus: paused\n---\n#work\n* [ ] excluded 📅 2026-05-01\n",
            ),
        ]);
        let view = parse("layout: tasks\nfrom: #work\nwhere: status = active\ngroup: agenda\n")
            .expect("task view");
        let shown = run(&index, &view);
        assert_eq!(shown.total, 5);
        assert_eq!(
            shown
                .tasks
                .iter()
                .map(|row| row.item.text.as_str())
                .collect::<Vec<_>>(),
            vec!["late", "planned", "today", "undated", "closed"]
        );
        let groups = agenda(&shown.tasks, "2026-05-10").expect("agenda");
        assert_eq!(
            groups
                .iter()
                .map(|group| (
                    group.kind.label(),
                    group
                        .items
                        .iter()
                        .map(|row| row.item.text.as_str())
                        .collect::<Vec<_>>()
                ))
                .collect::<Vec<_>>(),
            vec![
                ("Overdue", vec!["late"]),
                ("Today", vec!["today"]),
                ("Upcoming", vec!["planned"]),
                ("Undated", vec!["undated"]),
            ]
        );
        assert_eq!(
            agenda(&shown.tasks, "2026-02-30").map(|_| ()),
            Err("the agenda needs today's date as YYYY-MM-DD".to_owned())
        );
    }

    #[test]
    fn calendar_months_start_monday_first_and_use_four_to_six_weeks() {
        assert_eq!(month_shape("2026-05"), Some((31, 4)));
        assert_eq!(month_shape("2021-05"), Some((31, 5)));
        assert_eq!(month_shape("2026-02"), Some((28, 6)));
        assert_eq!(month_shape("2024-02"), Some((29, 3)));
        assert_eq!(month_shape("2026-13"), None);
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
        assert_eq!(
            parse("layout: tasks\ngroup: status\n").map(|_| ()),
            Err("a task view only supports `group: agenda`".to_owned())
        );
    }
}

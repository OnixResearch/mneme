//! Bounded table queries and rendered pages.

/// Stable identity of a table column. Authored and computed columns use
/// different id namespaces even when their labels match.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TableColumnKind {
    AuthoredProperty,
    BoundDocuments,
}

/// One table column advertised by a bounded query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableColumn {
    pub id: String,
    pub label: String,
    pub kind: TableColumnKind,
}

/// An explicit authored-cell to property-command mapping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableCellMapping {
    pub entity: mneme_core::RecordId,
    pub property: String,
}

/// One rendered table cell. Mapping is present only for an authored scalar
/// property; computed cells and unsupported values stay read-only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableCell {
    pub column: String,
    pub display: String,
    pub typed: Option<mneme_core::Value>,
    pub mapping: Option<TableCellMapping>,
    pub explanation: Option<String>,
}

impl TableCell {
    /// Parse user text using the existing typed value, never by implicit
    /// string coercion. Unsupported or absent values are read-only.
    pub fn value_from_text(&self, text: &str) -> Result<mneme_core::Value, super::super::UiError> {
        match self.typed.as_ref() {
            Some(mneme_core::Value::String(_)) => Ok(mneme_core::Value::string(text.to_owned())),
            Some(mneme_core::Value::Boolean(_)) => match text.trim() {
                "true" => Ok(mneme_core::Value::Boolean(true)),
                "false" => Ok(mneme_core::Value::Boolean(false)),
                _ => Err(super::super::UiError::State(
                    "boolean cell value must be true or false".to_owned(),
                )),
            },
            Some(mneme_core::Value::SignedInteger(_)) => text
                .trim()
                .parse::<num_bigint::BigInt>()
                .map(mneme_core::Value::integer)
                .map_err(|_| {
                    super::super::UiError::State(
                        "integer cell value is not a decimal integer".to_owned(),
                    )
                }),
            Some(mneme_core::Value::Double(_)) => text
                .trim()
                .parse::<f64>()
                .map(mneme_core::Value::double)
                .map_err(|_| {
                    super::super::UiError::State("double cell value is not a number".to_owned())
                }),
            Some(_) | None => Err(super::super::UiError::State(
                "cell has no editable typed value".to_owned(),
            )),
        }
    }
}

/// A stable row with its canonical and component identities.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableRow {
    pub projection: super::entities::ProjectionId,
    pub canonical: mneme_core::RecordId,
    pub label: String,
    pub cells: Vec<TableCell>,
}

/// A bounded filter over the visible row label and cell text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableFilter {
    pub text: String,
}

/// A deterministic sort over one stable column id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableSort {
    pub column: String,
    pub descending: bool,
}

/// One bounded table request. Ordering coverage is never upgraded to a global
/// claim merely because a page happens to contain every row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableQuery {
    pub offset: usize,
    pub limit: usize,
    pub filter: Option<TableFilter>,
    pub sort: Option<TableSort>,
}

impl Default for TableQuery {
    fn default() -> Self {
        TableQuery {
            offset: 0,
            limit: super::limits::TABLE_DEFAULT_LIMIT,
            filter: None,
            sort: None,
        }
    }
}

/// The ordering evidence attached to a table page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum OrderingCoverage {
    /// The displayed order was computed over the loaded page only.
    LoadedPage,
    /// The displayed order was computed over every row the query matched, so it
    /// is the same order the next page of the same query would continue.
    FullResult,
}

/// One bounded, revision-labelled table page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TablePage {
    pub metadata: super::ViewMetadata,
    pub columns: Vec<TableColumn>,
    pub rows: Vec<TableRow>,
    pub total_matching: usize,
    pub offset: usize,
    pub limit: usize,
    pub ordering: OrderingCoverage,
}

impl TablePage {
    /// Human-readable coverage. Explicitly says ordering is page-local.
    pub fn coverage_label(&self) -> String {
        let end = self.offset.saturating_add(self.rows.len());
        let ordering = match self.ordering {
            OrderingCoverage::LoadedPage => "ordering covers loaded page only",
            OrderingCoverage::FullResult => "ordering covers the full query result",
        };
        format!(
            "loaded rows {}..{end} of {} matching (page size {}) · {ordering}",
            self.offset, self.total_matching, self.limit
        )
    }

    /// The exact cell selected by stable row and column ids.
    pub fn cell(&self, row: mneme_core::RecordId, column: &str) -> Option<&TableCell> {
        self.rows
            .iter()
            .find(|candidate| candidate.canonical == row)
            .and_then(|row| row.cells.iter().find(|cell| cell.column == column))
    }
}

fn table_display(value: &mneme_core::Value) -> String {
    value
        .as_string()
        .map_or_else(|| mneme_core::text::render(value), str::to_owned)
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
pub(crate) fn build_table_page(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    query: &TableQuery,
) -> Result<TablePage, super::super::UiError> {
    let (page_size_rows, filter) = validate_table_query(query)?;
    let snapshot = workspace.snapshot()?;
    let metadata = super::ViewMetadata::from_snapshot(&snapshot, scope);
    let (property_names, documents_by_entity) = table_schema_data(&snapshot, scope);
    let columns = table_columns(&property_names);
    let mut rows = table_rows(&snapshot, scope, &property_names, &documents_by_entity);
    if let Some(filter) = filter {
        rows.retain(|row| row_matches(row, &filter));
    }
    sort_table_rows(&mut rows, &columns, query.sort.as_ref())?;
    Ok(select_page(metadata, columns, rows, query, page_size_rows))
}

fn row_matches(row: &TableRow, filter: &str) -> bool {
    row.label.to_lowercase().contains(filter)
        || row
            .cells
            .iter()
            .any(|cell| cell.display.to_lowercase().contains(filter))
}

fn select_page(
    metadata: super::ViewMetadata,
    columns: Vec<TableColumn>,
    rows: Vec<TableRow>,
    query: &TableQuery,
    page_size_rows: usize,
) -> TablePage {
    let total_matching = rows.len();
    let rows = rows
        .into_iter()
        .skip(query.offset)
        .take(page_size_rows)
        .collect();
    TablePage {
        metadata,
        columns,
        rows,
        total_matching,
        offset: query.offset,
        limit: page_size_rows,
        // Rows are filtered and sorted before the page is cut, so one page's
        // order is the whole matching result's order.
        ordering: OrderingCoverage::FullResult,
    }
}

fn validate_table_query(
    query: &TableQuery,
) -> Result<(usize, Option<String>), super::super::UiError> {
    if query.limit == 0 {
        return Err(super::super::UiError::State(
            "table page size must be positive".to_owned(),
        ));
    }
    let page_size_rows = query.limit.min(super::limits::TABLE_MAX_LIMIT);
    let filter = match query.filter.as_ref() {
        Some(filter) if filter.text.chars().count() > super::limits::TABLE_MAX_FILTER_CHARS => {
            return Err(super::super::UiError::State(format!(
                "table filter exceeds {} characters",
                super::limits::TABLE_MAX_FILTER_CHARS
            )));
        }
        Some(filter) if !filter.text.trim().is_empty() => Some(filter.text.to_lowercase()),
        Some(_) | None => None,
    };
    Ok((page_size_rows, filter))
}

fn table_schema_data(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
) -> (
    std::collections::BTreeSet<String>,
    std::collections::BTreeMap<mneme_core::RecordId, usize>,
) {
    let mut property_names = std::collections::BTreeSet::new();
    let mut documents_by_entity = std::collections::BTreeMap::new();
    for record in snapshot
        .records
        .iter()
        .filter(|record| record.scope == *scope)
    {
        match record.kind {
            mneme_core::RecordKind::Entity => {
                if let Some(properties) = record
                    .payload
                    .get("properties")
                    .and_then(mneme_core::Value::as_dictionary)
                {
                    for key in properties.keys().filter_map(mneme_core::Value::as_symbol) {
                        property_names.insert(key.as_str().to_owned());
                    }
                }
            }
            mneme_core::RecordKind::Document => {
                if let Ok(document) = mneme_doc::DocumentView::parse(record.clone())
                    && let Some(entity) = document.entity
                {
                    *documents_by_entity.entry(entity).or_insert(0) += 1;
                }
            }
            _ => {}
        }
    }
    (property_names, documents_by_entity)
}

fn table_columns(property_names: &std::collections::BTreeSet<String>) -> Vec<TableColumn> {
    let mut columns = property_names
        .iter()
        .map(|name| TableColumn {
            id: format!("property:{name}"),
            label: name.clone(),
            kind: TableColumnKind::AuthoredProperty,
        })
        .collect::<Vec<_>>();
    columns.push(TableColumn {
        id: "computed:bound-documents".to_owned(),
        label: "Bound documents".to_owned(),
        kind: TableColumnKind::BoundDocuments,
    });
    columns
}

fn table_rows(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
    property_names: &std::collections::BTreeSet<String>,
    documents_by_entity: &std::collections::BTreeMap<mneme_core::RecordId, usize>,
) -> Vec<TableRow> {
    snapshot
        .records
        .iter()
        .filter(|record| record.scope == *scope && record.kind == mneme_core::RecordKind::Entity)
        .map(|record| table_entity_row(record, property_names, documents_by_entity))
        .collect()
}

fn table_entity_row(
    record: &mneme_core::RecordEnvelope,
    property_names: &std::collections::BTreeSet<String>,
    documents_by_entity: &std::collections::BTreeMap<mneme_core::RecordId, usize>,
) -> TableRow {
    let label = record
        .payload
        .get("label")
        .and_then(mneme_core::Value::as_string)
        .unwrap_or("<unlabelled>")
        .to_owned();
    let cells = row_cells(record, property_names, documents_by_entity);
    TableRow {
        projection: super::entities::ProjectionId(format!("component.{}", record.record_id)),
        canonical: record.record_id,
        label,
        cells,
    }
}

fn row_cells(
    record: &mneme_core::RecordEnvelope,
    property_names: &std::collections::BTreeSet<String>,
    documents_by_entity: &std::collections::BTreeMap<mneme_core::RecordId, usize>,
) -> Vec<TableCell> {
    let properties = record
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary);
    let mut cells = Vec::with_capacity(property_names.len().saturating_add(1));
    cells.extend(
        property_names
            .iter()
            .map(|name| table_property_cell(record.record_id, name, properties)),
    );
    cells.push(table_document_cell(
        documents_by_entity
            .get(&record.record_id)
            .copied()
            .unwrap_or(0),
    ));
    cells
}

fn table_property_cell(
    entity: mneme_core::RecordId,
    name: &str,
    properties: Option<&std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>>,
) -> TableCell {
    let column = format!("property:{name}");
    match properties.and_then(|dict| dict.get(&mneme_core::Value::symbol(name.to_owned()))) {
        Some(value) => present_property(column, entity, name, value),
        None => absent_property(column),
    }
}

fn present_property(
    column: String,
    entity: mneme_core::RecordId,
    name: &str,
    value: &mneme_core::Value,
) -> TableCell {
    let is_editable = super::entities::editable_scalar(value);
    TableCell {
        column,
        display: table_display(value),
        typed: Some(value.clone()),
        mapping: is_editable.then(|| TableCellMapping {
            entity,
            property: name.to_owned(),
        }),
        explanation: (!is_editable).then(|| {
            "unsupported typed property; inspect as data, not an editable string".to_owned()
        }),
    }
}

fn absent_property(column: String) -> TableCell {
    TableCell {
        column,
        display: String::new(),
        typed: None,
        mapping: None,
        explanation: Some(
            "property is absent; add it through the property editor before editing".to_owned(),
        ),
    }
}

fn table_document_cell(documents: usize) -> TableCell {
    TableCell {
        column: "computed:bound-documents".to_owned(),
        display: documents.to_string(),
        typed: Some(mneme_core::Value::integer(documents as i64)),
        mapping: None,
        explanation: Some(
            "computed from document bindings; edit bound documents or authored entity properties"
                .to_owned(),
        ),
    }
}

fn sort_table_rows(
    rows: &mut [TableRow],
    columns: &[TableColumn],
    sort: Option<&TableSort>,
) -> Result<(), super::super::UiError> {
    if let Some(sort) = sort {
        if !columns.iter().any(|column| column.id == sort.column) {
            return Err(super::super::UiError::State(format!(
                "unknown table column {}",
                sort.column
            )));
        }
        rows.sort_by(|left, right| compare_rows(left, right, sort));
    } else {
        rows.sort_by_key(|left| left.canonical.to_hex());
    }
    Ok(())
}

fn compare_rows(left: &TableRow, right: &TableRow, sort: &TableSort) -> std::cmp::Ordering {
    let order = sort_key(left, &sort.column)
        .cmp(&sort_key(right, &sort.column))
        .then_with(|| left.canonical.to_hex().cmp(&right.canonical.to_hex()));
    if sort.descending {
        order.reverse()
    } else {
        order
    }
}

fn sort_key<'a>(row: &'a TableRow, column: &str) -> Option<&'a mneme_core::Value> {
    row.cells
        .iter()
        .find(|cell| cell.column == column)
        .and_then(|cell| cell.typed.as_ref())
}

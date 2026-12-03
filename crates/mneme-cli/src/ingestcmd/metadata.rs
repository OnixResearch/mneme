//! Bibliographic metadata fetching, parsing, normalization, and citekey generation.

use super::transport::HttpTransport;

const DEFAULT_ARXIV_API_BASE: &str = "https://export.arxiv.org/api/query";
const DEFAULT_DOI_API_BASE: &str = "https://api.crossref.org/works";
const DEFAULT_ARXIV_PDF_BASE: &str = "https://arxiv.org/pdf";

const STOPWORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "by", "for", "from", "in", "into", "is", "of", "on", "or",
    "the", "to", "via", "with",
];

/// Normalized bibliographic metadata for one paper.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) struct Paper {
    pub(crate) canonical_id: String,
    pub(crate) arxiv_id: Option<String>,
    pub(crate) doi: Option<String>,
    pub(crate) title: String,
    pub(crate) authors: Vec<String>,
    pub(crate) published_date: Option<String>,
    pub(crate) published_year: Option<u32>,
    pub(crate) abstract_text: Option<String>,
    pub(crate) source_url: String,
    pub(crate) pdf_url: Option<String>,
    pub(crate) citekey: String,
}

/// Optional endpoint overrides (used in offline integration tests).
#[derive(Debug, Clone, Default)]
pub(crate) struct EndpointOverrides {
    pub(crate) arxiv_api_base: Option<String>,
    pub(crate) doi_api_base: Option<String>,
    pub(crate) arxiv_pdf_base: Option<String>,
}

/// Element name looked up inside one XML fragment.
#[derive(Clone, Copy)]
struct XmlTag(&'static str);

/// Attribute name looked up inside one XML tag.
#[derive(Clone, Copy)]
struct AttrName(&'static str);

/// One arXiv Atom `<entry>` together with the identifier that requested it.
struct ArxivEntry<'a> {
    canonical: &'a str,
    query_id: &'a str,
    entry: &'a str,
    entry_id: String,
}

/// Normalized fields parsed from one arXiv Atom entry.
struct ArxivFields {
    title: String,
    authors: Vec<String>,
    published_date: Option<String>,
    published_year: Option<u32>,
    abstract_text: Option<String>,
    doi: Option<String>,
    source_url: String,
    pdf_url: Option<String>,
}

/// Normalized fields parsed from one CrossRef `message` object.
struct CrossrefFields {
    authors: Vec<String>,
    published_date: Option<String>,
    published_year: Option<u32>,
    abstract_text: Option<String>,
    source_url: String,
    pdf_url: Option<String>,
}

/// Fetch and normalize metadata for a validated `PaperId`.
pub(crate) fn fetch(
    transport: &dyn HttpTransport,
    id: &super::identifier::PaperId,
    overrides: &EndpointOverrides,
) -> Result<Paper, String> {
    match id {
        super::identifier::PaperId::Arxiv { query_id, .. } => {
            let base = overrides
                .arxiv_api_base
                .as_deref()
                .unwrap_or(DEFAULT_ARXIV_API_BASE)
                .trim_end_matches('/');
            let url = format!("{base}?id_list={}", percent_encode(query_id));
            let bytes = transport.get(super::transport::GetRequest {
                url: &url,
                accept: "application/atom+xml, application/xml",
                max_bytes: super::transport::MAX_METADATA_BYTES,
            })?;
            let xml = std::str::from_utf8(&bytes)
                .map_err(|_| format!("arXiv response from {url} is not valid UTF-8"))?;
            parse_arxiv_atom(xml, id, overrides.arxiv_pdf_base.as_deref())
        }
        super::identifier::PaperId::Doi { canonical } => {
            let base = overrides
                .doi_api_base
                .as_deref()
                .unwrap_or(DEFAULT_DOI_API_BASE)
                .trim_end_matches('/');
            let url = format!("{base}/{}", percent_encode(canonical));
            let bytes = transport.get(super::transport::GetRequest {
                url: &url,
                accept: "application/json",
                max_bytes: super::transport::MAX_METADATA_BYTES,
            })?;
            parse_crossref_json(&bytes, id)
        }
    }
}

/// Parse an arXiv Atom XML response into normalized `Paper`.
pub(crate) fn parse_arxiv_atom(
    xml: &str,
    id: &super::identifier::PaperId,
    pdf_base_override: Option<&str>,
) -> Result<Paper, String> {
    let super::identifier::PaperId::Arxiv {
        canonical,
        query_id,
    } = id
    else {
        return Err("expected arXiv identifier".to_owned());
    };

    let entry = extract_tag_inner(xml, XmlTag("entry"))
        .ok_or_else(|| format!("arXiv feed contained no <entry> for {canonical}"))?;
    let entry = ArxivEntry {
        canonical,
        query_id,
        entry,
        entry_id: arxiv_entry_id(entry),
    };
    let fields = entry.fields(pdf_base_override)?;
    Ok(fields.into_paper(id, canonical))
}

fn arxiv_entry_id(entry: &str) -> String {
    extract_tag_inner(entry, XmlTag("id"))
        .map(|s| decode_xml_entities(s.trim()))
        .unwrap_or_default()
}

impl<'a> ArxivEntry<'a> {
    fn fields(&self, pdf_base_override: Option<&str>) -> Result<ArxivFields, String> {
        self.reject_api_error()?;
        let (published_date, published_year) = self.published();
        Ok(ArxivFields {
            title: self.title()?,
            authors: self.authors()?,
            published_date,
            published_year,
            abstract_text: self.abstract_text(),
            doi: self.doi(),
            source_url: self.source_url(),
            pdf_url: self.pdf_url(pdf_base_override),
        })
    }

    fn reject_api_error(&self) -> Result<(), String> {
        if !self.entry_id.contains("/api/errors") {
            return Ok(());
        }
        let summary = extract_tag_inner(self.entry, XmlTag("summary"))
            .map(normalize_xml_text)
            .unwrap_or_else(|| "unknown arXiv API error".to_owned());
        Err(format!("arXiv API error for {}: {summary}", self.canonical))
    }

    fn title(&self) -> Result<String, String> {
        let raw_title = extract_tag_inner(self.entry, XmlTag("title"))
            .ok_or_else(|| format!("arXiv entry missing <title> for {}", self.canonical))?;
        let title = normalize_xml_text(raw_title);
        if title.is_empty() || title.eq_ignore_ascii_case("error") {
            return Err(format!(
                "arXiv entry returned invalid title for {}",
                self.canonical
            ));
        }
        Ok(title)
    }

    fn authors(&self) -> Result<Vec<String>, String> {
        let authors = extract_arxiv_authors(self.entry);
        if authors.is_empty() {
            return Err(format!(
                "arXiv entry missing authors for {}",
                self.canonical
            ));
        }
        Ok(authors)
    }

    fn published(&self) -> (Option<String>, Option<u32>) {
        parse_iso_date(
            extract_tag_inner(self.entry, XmlTag("published"))
                .map(str::trim)
                .unwrap_or_default(),
        )
    }

    fn abstract_text(&self) -> Option<String> {
        extract_tag_inner(self.entry, XmlTag("summary"))
            .map(normalize_xml_text)
            .filter(|s| !s.is_empty())
    }

    fn doi(&self) -> Option<String> {
        extract_tag_inner(self.entry, XmlTag("arxiv:doi"))
            .or_else(|| extract_tag_inner(self.entry, XmlTag("doi")))
            .map(|s| decode_xml_entities(s.trim()).to_ascii_lowercase())
            .filter(|s| s.starts_with("10."))
    }

    fn source_url(&self) -> String {
        if self.entry_id.starts_with("http://") || self.entry_id.starts_with("https://") {
            self.entry_id.clone()
        } else {
            format!("https://arxiv.org/abs/{}", self.query_id)
        }
    }

    fn pdf_url(&self, pdf_base_override: Option<&str>) -> Option<String> {
        match pdf_base_override {
            Some(base) => Some(format!(
                "{}/{}.pdf",
                base.trim_end_matches('/'),
                self.query_id
            )),
            None => extract_arxiv_pdf_link(self.entry)
                .or_else(|| Some(format!("{DEFAULT_ARXIV_PDF_BASE}/{}.pdf", self.query_id))),
        }
    }
}

impl ArxivFields {
    fn into_paper(self, id: &super::identifier::PaperId, canonical: &str) -> Paper {
        let citekey = generate_citekey(&self.authors, self.published_year, &self.title);
        Paper {
            canonical_id: id.external_id(),
            arxiv_id: Some(canonical.to_owned()),
            doi: self.doi,
            title: self.title,
            authors: self.authors,
            published_date: self.published_date,
            published_year: self.published_year,
            abstract_text: self.abstract_text,
            source_url: self.source_url,
            pdf_url: self.pdf_url,
            citekey,
        }
    }
}

/// Parse a CrossRef `/works/<doi>` JSON response into normalized `Paper`.
pub(crate) fn parse_crossref_json(
    bytes: &[u8],
    id: &super::identifier::PaperId,
) -> Result<Paper, String> {
    let super::identifier::PaperId::Doi { canonical } = id else {
        return Err("expected DOI identifier".to_owned());
    };
    let root: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("invalid CrossRef JSON for {canonical}: {error}"))?;
    let message = crossref_message(&root, canonical)?;
    let title = crossref_title(message, canonical)?;
    let fields = crossref_fields(message, canonical);
    Ok(fields.into_paper(id, canonical, title))
}

fn crossref_message<'a>(
    root: &'a serde_json::Value,
    canonical: &str,
) -> Result<&'a serde_json::Map<String, serde_json::Value>, String> {
    root.get("message")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| format!("CrossRef response missing 'message' object for {canonical}"))
}

fn crossref_title(
    message: &serde_json::Map<String, serde_json::Value>,
    canonical: &str,
) -> Result<String, String> {
    let raw_title = message
        .get("title")
        .and_then(serde_json::Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("CrossRef response missing title for {canonical}"))?;
    let title = normalize_markup_text(raw_title);
    if title.is_empty() {
        return Err(format!("CrossRef response had empty title for {canonical}"));
    }
    Ok(title)
}

fn crossref_fields(
    message: &serde_json::Map<String, serde_json::Value>,
    canonical: &str,
) -> CrossrefFields {
    let (published_date, published_year) = extract_crossref_date(message);
    CrossrefFields {
        authors: extract_crossref_authors(message),
        published_date,
        published_year,
        abstract_text: crossref_abstract(message),
        source_url: crossref_source_url(message, canonical),
        pdf_url: extract_crossref_pdf_url(message),
    }
}

fn crossref_abstract(message: &serde_json::Map<String, serde_json::Value>) -> Option<String> {
    message
        .get("abstract")
        .and_then(serde_json::Value::as_str)
        .map(normalize_markup_text)
        .filter(|s| !s.is_empty())
}

fn crossref_source_url(
    message: &serde_json::Map<String, serde_json::Value>,
    canonical: &str,
) -> String {
    message
        .get("URL")
        .and_then(serde_json::Value::as_str)
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        .map_or_else(|| format!("https://doi.org/{canonical}"), str::to_owned)
}

impl CrossrefFields {
    fn into_paper(self, id: &super::identifier::PaperId, canonical: &str, title: String) -> Paper {
        let citekey = generate_citekey(&self.authors, self.published_year, &title);
        Paper {
            canonical_id: id.external_id(),
            arxiv_id: canonical.strip_prefix("10.48550/arxiv.").map(str::to_owned),
            doi: Some(canonical.to_owned()),
            title,
            authors: self.authors,
            published_date: self.published_date,
            published_year: self.published_year,
            abstract_text: self.abstract_text,
            source_url: self.source_url,
            pdf_url: self.pdf_url,
            citekey,
        }
    }
}

/// Generate a deterministic citation key like `quek2026memo`.
pub(crate) fn generate_citekey(authors: &[String], year: Option<u32>, title: &str) -> String {
    let author_part = citekey_author_part(authors);
    let year_part = year.map_or_else(|| "nd".to_owned(), |y| y.to_string());
    let title_part = citekey_title_part(title);
    format!("{author_part}{year_part}{title_part}")
}

fn citekey_author_part(authors: &[String]) -> String {
    authors
        .first()
        .map(|name| extract_family_name(name))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "anon".to_owned())
}

fn citekey_title_part(title: &str) -> String {
    let words: Vec<String> = title
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    words
        .iter()
        .find(|w| !STOPWORDS.contains(&w.as_str()))
        .or_else(|| words.first())
        .cloned()
        .unwrap_or_else(|| "paper".to_owned())
}

fn extract_family_name(name: &str) -> String {
    let base = if let Some((before_comma, _)) = name.split_once(',') {
        before_comma.trim()
    } else {
        name.split_whitespace().last().unwrap_or(name)
    };
    base.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn extract_crossref_authors(message: &serde_json::Map<String, serde_json::Value>) -> Vec<String> {
    let Some(arr) = message.get("author").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let mut authors = Vec::new();
    for item in arr {
        push_crossref_author(&mut authors, item);
    }
    authors
}

fn json_trimmed<'a>(
    obj: &'a serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Option<&'a str> {
    obj.get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
}

fn crossref_author_name(item: &serde_json::Value) -> String {
    let Some(obj) = item.as_object() else {
        return String::new();
    };
    let given = json_trimmed(obj, "given");
    let family = json_trimmed(obj, "family");
    match (given, family) {
        (Some(g), Some(f)) if !g.is_empty() && !f.is_empty() => format!("{g} {f}"),
        (_, Some(f)) if !f.is_empty() => f.to_owned(),
        (Some(g), _) if !g.is_empty() => g.to_owned(),
        _ => json_trimmed(obj, "name").unwrap_or("").to_owned(),
    }
}

/// Append one normalized Crossref author name when the entry carries one.
fn push_crossref_author(authors: &mut Vec<String>, item: &serde_json::Value) {
    let full = crossref_author_name(item);
    if !full.is_empty() {
        authors.push(collapse_whitespace(&full));
    }
}

fn extract_crossref_date(
    message: &serde_json::Map<String, serde_json::Value>,
) -> (Option<String>, Option<u32>) {
    for field in ["published-print", "published-online", "issued", "created"] {
        if let Some(date) = crossref_field_date(message, field) {
            return date;
        }
    }
    (None, None)
}

fn crossref_field_date(
    message: &serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Option<(Option<String>, Option<u32>)> {
    let parts = message
        .get(field)
        .and_then(|v| v.get("date-parts"))
        .and_then(serde_json::Value::as_array)
        .and_then(|outer| outer.first())
        .and_then(serde_json::Value::as_array)?;
    let year = parts
        .first()
        .and_then(serde_json::Value::as_u64)
        .and_then(|y| u32::try_from(y).ok())?;
    Some(format_crossref_date(year, parts))
}

fn format_crossref_date(year: u32, parts: &[serde_json::Value]) -> (Option<String>, Option<u32>) {
    let month = parts.get(1).and_then(serde_json::Value::as_u64);
    let day = parts.get(2).and_then(serde_json::Value::as_u64);
    let formatted = match (month, day) {
        (Some(m), Some(d)) => format!("{year:04}-{m:02}-{d:02}"),
        (Some(m), None) => format!("{year:04}-{m:02}"),
        _ => format!("{year:04}"),
    };
    (Some(formatted), Some(year))
}

fn extract_crossref_pdf_url(
    message: &serde_json::Map<String, serde_json::Value>,
) -> Option<String> {
    let links = message.get("link").and_then(serde_json::Value::as_array)?;
    links.iter().find_map(crossref_pdf_link_url)
}

fn crossref_pdf_link_url(link: &serde_json::Value) -> Option<String> {
    let obj = link.as_object()?;
    let is_pdf = obj
        .get("content-type")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|ct| ct.eq_ignore_ascii_case("application/pdf"));
    if !is_pdf {
        return None;
    }
    obj.get("URL")
        .and_then(serde_json::Value::as_str)
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        .map(str::to_owned)
}

fn extract_arxiv_authors(entry: &str) -> Vec<String> {
    let mut authors = Vec::new();
    let mut rest = entry;
    while let Some(start) = rest.find("<author>") {
        let after_start = &rest[start.saturating_add("<author>".len())..];
        let Some(end) = after_start.find("</author>") else {
            break;
        };
        push_arxiv_author(&mut authors, &after_start[..end]);
        rest = &after_start[end.saturating_add("</author>".len())..];
    }
    authors
}

/// Append the normalized `<name>` of one arXiv `<author>` block when present.
fn push_arxiv_author(authors: &mut Vec<String>, block: &str) {
    if let Some(name) = extract_tag_inner(block, XmlTag("name")) {
        let normalized = normalize_xml_text(name);
        if !normalized.is_empty() {
            authors.push(normalized);
        }
    }
}

fn extract_arxiv_pdf_link(entry: &str) -> Option<String> {
    let mut rest = entry;
    while let Some(pos) = rest.find("<link ") {
        let after = &rest[pos..];
        let Some(close) = after.find('>') else {
            break;
        };
        let tag = &after[..=close];
        if (tag.contains("title=\"pdf\"") || tag.contains("title='pdf'"))
            && let Some(href) = extract_attr(tag, AttrName("href"))
            && (href.starts_with("https://") || href.starts_with("http://"))
        {
            return Some(decode_xml_entities(href));
        }
        rest = &after[close.saturating_add(1)..];
    }
    None
}

fn extract_attr(tag: &str, attr: AttrName) -> Option<&str> {
    for quote in ['"', '\''] {
        let needle = format!("{}={quote}", attr.0);
        if let Some(idx) = tag.find(&needle) {
            let after = &tag[idx.saturating_add(needle.len())..];
            if let Some(end) = after.find(quote) {
                return Some(&after[..end]);
            }
        }
    }
    None
}

fn extract_tag_inner(xml: &str, tag: XmlTag) -> Option<&str> {
    let open_exact = format!("<{}>", tag.0);
    let open_with_attrs = format!("<{} ", tag.0);
    let close = format!("</{}>", tag.0);

    let start_idx = if let Some(idx) = xml.find(&open_exact) {
        idx.saturating_add(open_exact.len())
    } else {
        let idx = xml.find(&open_with_attrs)?;
        let after = &xml[idx..];
        let gt = after.find('>')?;
        idx.saturating_add(gt).saturating_add(1)
    };

    let rest = &xml[start_idx..];
    let end_idx = rest.find(&close)?;
    Some(&rest[..end_idx])
}

fn parse_iso_date(raw: &str) -> (Option<String>, Option<u32>) {
    let trimmed = raw.trim();
    if trimmed.len() < 4 {
        return (None, None);
    }
    let Ok(year) = trimmed[..4].parse::<u32>() else {
        return (None, None);
    };
    let date_part = trimmed.split('T').next().unwrap_or(trimmed);
    if date_part.len() >= 10 && date_part.as_bytes()[4] == b'-' && date_part.as_bytes()[7] == b'-' {
        return (Some(date_part[..10].to_owned()), Some(year));
    }
    (Some(format!("{year:04}")), Some(year))
}

fn normalize_xml_text(raw: &str) -> String {
    collapse_whitespace(&decode_xml_entities(raw))
}

fn normalize_markup_text(raw: &str) -> String {
    collapse_whitespace(&decode_xml_entities(&strip_markup_tags(raw)))
}

fn strip_markup_tags(raw: &str) -> String {
    let mut stripped = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(lt) = rest.find('<') {
        stripped.push_str(&rest[..lt]);
        rest = strip_one_tag(&mut stripped, &rest[lt..]);
    }
    stripped.push_str(rest);
    stripped
}

/// Strip one `<...>` tag at the start of `rest`, returning the remainder.
fn strip_one_tag<'a>(stripped: &mut String, rest: &'a str) -> &'a str {
    let after = &rest[1..];
    let Some(gt) = after.find('>') else {
        stripped.push_str(rest);
        return "";
    };
    if markup_tag_is_break(&after[..gt]) {
        stripped.push(' ');
    }
    &after[gt.saturating_add(1)..]
}

fn markup_tag_is_break(tag: &str) -> bool {
    matches!(
        tag.trim().to_ascii_lowercase().as_str(),
        "br" | "br/" | "/p" | "/jats:p" | "p" | "jats:p"
    )
}

fn collapse_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode_xml_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = decode_one_entity(&mut out, &rest[amp..]);
    }
    out.push_str(rest);
    out
}

/// Decode one `&...;` entity at the start of `rest`, returning the remainder.
fn decode_one_entity<'a>(out: &mut String, rest: &'a str) -> &'a str {
    let after_amp = &rest[1..];
    let Some(semi) = after_amp.find(';') else {
        out.push('&');
        return after_amp;
    };
    let entity = &after_amp[..semi];
    let Some(decoded) = decode_single_entity(entity) else {
        out.push('&');
        return after_amp;
    };
    out.push_str(&decoded);
    &after_amp[semi.saturating_add(1)..]
}

fn decode_single_entity(entity: &str) -> Option<String> {
    match entity {
        "amp" => Some("&".to_owned()),
        "lt" => Some("<".to_owned()),
        "gt" => Some(">".to_owned()),
        "quot" => Some("\"".to_owned()),
        "apos" => Some("'".to_owned()),
        _ if entity.starts_with("#x") || entity.starts_with("#X") => {
            let code = u32::from_str_radix(&entity[2..], 16).ok()?;
            char::from_u32(code).map(|c| c.to_string())
        }
        _ if entity.starts_with('#') => {
            let code = entity[1..].parse::<u32>().ok()?;
            char::from_u32(code).map(|c| c.to_string())
        }
        _ => None,
    }
}

fn percent_encode(input: &str) -> String {
    let mut encoded = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            _ => {
                encoded.push('%');
                encoded.push(hex_upper(byte >> 4));
                encoded.push(hex_upper(byte & 0x0f));
            }
        }
    }
    encoded
}

fn hex_upper(nibble: u8) -> char {
    match nibble {
        0..=9 => char::from(b'0'.saturating_add(nibble)),
        10..=15 => char::from(b'A'.saturating_add(nibble.saturating_sub(10))),
        _ => '0',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_ARXIV_ATOM: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:arxiv="http://arxiv.org/schemas/atom">
  <entry>
    <id>http://arxiv.org/abs/2611.18859v1</id>
    <published>2026-11-24T18:00:00Z</published>
    <title>Memo: Deterministic
      Memory &amp; Recall</title>
    <summary>We present Memo, a deterministic memory system.</summary>
    <author><name>Alice Quek</name></author>
    <author><name>Bob Smith</name></author>
    <arxiv:doi>10.48550/arXiv.2611.18859</arxiv:doi>
    <link title="pdf" href="https://arxiv.org/pdf/2611.18859v1" rel="related" type="application/pdf"/>
  </entry>
</feed>"#;

    const SAMPLE_CROSSREF_JSON: &str = r#"{
  "status": "ok",
  "message": {
    "DOI": "10.1145/358916.361990",
    "title": ["<i>Mneme</i>: Durable External Memory"],
    "author": [
      { "given": "Jane", "family": "Doe" },
      { "given": "John", "family": "Roe" }
    ],
    "published-print": { "date-parts": [[2025, 6, 15]] },
    "abstract": "<jats:p>A system for durable memory.</jats:p>",
    "URL": "https://doi.org/10.1145/358916.361990",
    "link": [
      { "URL": "https://example.org/mneme.pdf", "content-type": "application/pdf" }
    ]
  }
}"#;

    #[test]
    fn fetches_and_normalizes_arxiv_atom_offline() -> Result<(), String> {
        let id = crate::ingestcmd::identifier::parse_arxiv_id("2611.18859")?;
        let mut transport = crate::ingestcmd::transport::Mock::new();
        transport.insert_ok(
            "https://export.arxiv.org/api/query?id_list=2611.18859",
            SAMPLE_ARXIV_ATOM.as_bytes(),
        );
        let meta = fetch(&transport, &id, &EndpointOverrides::default())?;
        assert_eq!(meta.canonical_id, "arxiv:2611.18859");
        assert_eq!(meta.arxiv_id.as_deref(), Some("2611.18859"));
        assert_eq!(meta.doi.as_deref(), Some("10.48550/arxiv.2611.18859"));
        assert_eq!(meta.title, "Memo: Deterministic Memory & Recall");
        assert_eq!(meta.authors, vec!["Alice Quek", "Bob Smith"]);
        assert_eq!(meta.published_date.as_deref(), Some("2026-11-24"));
        assert_eq!(meta.published_year, Some(2026));
        assert_eq!(meta.citekey, "quek2026memo");
        assert_eq!(
            meta.pdf_url.as_deref(),
            Some("https://arxiv.org/pdf/2611.18859v1")
        );
        Ok(())
    }

    #[test]
    fn fetches_and_normalizes_crossref_doi_offline() -> Result<(), String> {
        let id = crate::ingestcmd::identifier::parse_doi("10.1145/358916.361990")?;
        let mut transport = crate::ingestcmd::transport::Mock::new();
        transport.insert_ok(
            "https://api.crossref.org/works/10.1145%2F358916.361990",
            SAMPLE_CROSSREF_JSON.as_bytes(),
        );
        let meta = fetch(&transport, &id, &EndpointOverrides::default())?;
        assert_eq!(meta.canonical_id, "doi:10.1145/358916.361990");
        assert_eq!(meta.doi.as_deref(), Some("10.1145/358916.361990"));
        assert_eq!(meta.title, "Mneme: Durable External Memory");
        assert_eq!(meta.authors, vec!["Jane Doe", "John Roe"]);
        assert_eq!(meta.published_date.as_deref(), Some("2025-06-15"));
        assert_eq!(meta.published_year, Some(2025));
        assert_eq!(
            meta.abstract_text.as_deref(),
            Some("A system for durable memory.")
        );
        assert_eq!(
            meta.pdf_url.as_deref(),
            Some("https://example.org/mneme.pdf")
        );
        assert_eq!(meta.citekey, "doe2025mneme");
        Ok(())
    }

    #[test]
    fn fails_closed_on_fetch_error_or_empty_feed() -> Result<(), String> {
        let id = crate::ingestcmd::identifier::parse_arxiv_id("2611.18859")?;
        let mut transport = crate::ingestcmd::transport::Mock::new();
        transport.insert_err(
            "https://export.arxiv.org/api/query?id_list=2611.18859",
            "HTTP 503",
        );
        assert!(fetch(&transport, &id, &EndpointOverrides::default()).is_err());

        let mut empty_feed = crate::ingestcmd::transport::Mock::new();
        empty_feed.insert_ok(
            "https://export.arxiv.org/api/query?id_list=2611.18859",
            b"<feed></feed>".to_vec(),
        );
        assert!(fetch(&empty_feed, &id, &EndpointOverrides::default()).is_err());
        Ok(())
    }

    #[test]
    fn generates_citekeys_skipping_stopwords() {
        assert_eq!(
            generate_citekey(
                &["Theodor Adorno".to_owned()],
                Some(1966),
                "The Dialectic of Enlightenment"
            ),
            "adorno1966dialectic"
        );
        assert_eq!(
            generate_citekey(&["O'Connor, Mary".to_owned()], Some(2024), "On Memory"),
            "oconnor2024memory"
        );
        assert_eq!(generate_citekey(&[], None, "All"), "anonndall");
    }
}

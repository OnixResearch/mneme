//! Strict identifier validation and canonical normalization for arXiv IDs and DOIs.

/// Canonical bibliographic identifier supported by `mneme ingest`.
#[derive(Debug, Clone, PartialEq, Eq)]
// Each identifier kind specifies both canonical spelling and metadata service.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum PaperId {
    Arxiv {
        /// Version-stripped canonical arXiv ID (e.g. `2611.18859` or `hep-th/9901001`).
        canonical: String,
        /// Exact normalized ID including optional version suffix if supplied (e.g. `2611.18859v1`).
        query_id: String,
    },
    Doi {
        /// Lowercase canonical DOI (e.g. `10.48550/arxiv.2611.18859`).
        canonical: String,
    },
}

impl PaperId {
    /// Canonical `external-id` string (e.g. `arxiv:2611.18859` or `doi:10.1145/12345`).
    pub(crate) fn external_id(&self) -> String {
        match self {
            Self::Arxiv { canonical, .. } => format!("arxiv:{canonical}"),
            Self::Doi { canonical } => format!("doi:{canonical}"),
        }
    }
}

/// Original operator-supplied identifier text, kept verbatim for refusals.
#[derive(Clone, Copy)]
struct RawId<'a>(&'a str);

/// arXiv identifier split around its optional version suffix.
#[derive(Clone, Copy)]
struct ArxivVersionParts<'a> {
    before: &'a str,
    after: &'a str,
}

impl<'a> ArxivVersionParts<'a> {
    /// Whether `after` is a version suffix attached to a numeric identifier.
    ///
    /// Everything after `v` must be ASCII digits and the part before `v` must
    /// end with a digit, so old-style archive names containing `v` such as
    /// `math-ph/0101001` are not mis-split.
    fn is_suffix(&self) -> bool {
        !self.after.is_empty()
            && self.after.bytes().all(|b| b.is_ascii_digit())
            && self
                .before
                .bytes()
                .last()
                .is_some_and(|b| b.is_ascii_digit())
    }
}

/// Validate and normalize an arXiv identifier.
///
/// Accepts bare IDs (`2611.18859`, `2611.18859v2`, `hep-th/9901001`),
/// `arXiv:`/`arxiv:` prefixes, and `https://arxiv.org/{abs,pdf}/<id>` URLs.
/// Refuses empty strings, whitespace, path traversal, queries, fragments, and
/// malformed identifiers.
pub(crate) fn parse_arxiv_id(raw: &str) -> Result<PaperId, String> {
    let stripped = strip_arxiv_id_input(RawId(raw))?;
    let (base, version_suffix) = split_arxiv_version(stripped)?;
    if let Some(parts) = validate_new_arxiv(base) {
        return Ok(arxiv_paper_id(parts, version_suffix));
    }
    if let Some(parts) = validate_old_arxiv(base) {
        return Ok(arxiv_paper_id(parts, version_suffix));
    }
    Err(format!("malformed arXiv ID: {raw}"))
}

fn strip_arxiv_id_input(raw: RawId<'_>) -> Result<&str, String> {
    let trimmed = raw.0.trim();
    if trimmed.is_empty() {
        return Err("arXiv ID must not be empty".to_owned());
    }
    let stripped = strip_arxiv_prefix(trimmed);
    if arxiv_id_is_malformed(stripped) {
        return Err(format!("malformed arXiv ID: {}", raw.0));
    }
    Ok(stripped)
}

fn arxiv_id_is_malformed(stripped: &str) -> bool {
    stripped.is_empty()
        || stripped.contains("..")
        || stripped.contains('?')
        || stripped.contains('#')
        || stripped.chars().any(char::is_whitespace)
}

fn arxiv_paper_id(
    (canonical, query_base): (String, String),
    version_suffix: Option<String>,
) -> PaperId {
    let query_id = match version_suffix {
        Some(version) => format!("{query_base}{version}"),
        None => query_base,
    };
    PaperId::Arxiv {
        canonical,
        query_id,
    }
}

/// Validate and normalize a DOI.
///
/// Accepts bare DOIs (`10.1145/12345.6789`), `doi:`/`DOI:` prefixes, and
/// `https://doi.org/<doi>` / `https://dx.doi.org/<doi>` URLs.
/// Refuses empty strings, whitespace, control characters, path traversal, and
/// malformed registrant/suffix syntax.
pub(crate) fn parse_doi(raw: &str) -> Result<PaperId, String> {
    let stripped = strip_doi_input(RawId(raw))?;
    let (prefix, suffix) = split_doi_prefix_suffix(stripped, RawId(raw))?;
    validate_doi_registrant(prefix, RawId(raw))?;
    if !suffix.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(format!("malformed DOI suffix: {raw}"));
    }
    Ok(PaperId::Doi {
        canonical: stripped.to_ascii_lowercase(),
    })
}

fn strip_doi_input(raw: RawId<'_>) -> Result<&str, String> {
    let trimmed = raw.0.trim();
    if trimmed.is_empty() {
        return Err("DOI must not be empty".to_owned());
    }
    let stripped = strip_doi_prefix(trimmed);
    if doi_is_malformed(stripped) {
        return Err(format!("malformed DOI: {}", raw.0));
    }
    Ok(stripped)
}

fn doi_is_malformed(stripped: &str) -> bool {
    stripped.is_empty()
        || stripped.contains("..")
        || stripped.contains('?')
        || stripped.contains('#')
        || stripped
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
}

fn split_doi_prefix_suffix<'a>(
    stripped: &'a str,
    raw: RawId<'_>,
) -> Result<(&'a str, &'a str), String> {
    let Some((prefix, suffix)) = stripped.split_once('/') else {
        return Err(format!("malformed DOI (missing '/'): {}", raw.0));
    };
    if suffix.is_empty() || suffix.starts_with('/') {
        return Err(format!("malformed DOI (empty suffix): {}", raw.0));
    }
    Ok((prefix, suffix))
}

fn validate_doi_registrant(prefix: &str, raw: RawId<'_>) -> Result<(), String> {
    let Some(registrant) = prefix.strip_prefix("10.") else {
        return Err(format!("malformed DOI (must start with '10.'): {}", raw.0));
    };
    if registrant.len() < 4
        || !registrant
            .split('.')
            .all(|seg| !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(format!("malformed DOI registrant: {}", raw.0));
    }
    Ok(())
}

fn strip_arxiv_prefix(input: &str) -> &str {
    for prefix in [
        "https://arxiv.org/abs/",
        "http://arxiv.org/abs/",
        "https://arxiv.org/pdf/",
        "http://arxiv.org/pdf/",
    ] {
        if let Some(rest) = input.strip_prefix(prefix) {
            return rest.strip_suffix(".pdf").unwrap_or(rest);
        }
    }
    if input.len() >= 6 && input[..6].eq_ignore_ascii_case("arxiv:") {
        return &input[6..];
    }
    input
}

fn strip_doi_prefix(input: &str) -> &str {
    for prefix in [
        "https://doi.org/",
        "http://doi.org/",
        "https://dx.doi.org/",
        "http://dx.doi.org/",
    ] {
        if let Some(rest) = input.strip_prefix(prefix) {
            return rest;
        }
    }
    if input.len() >= 4 && input[..4].eq_ignore_ascii_case("doi:") {
        return input[4..].trim_start();
    }
    input
}

fn split_arxiv_version(input: &str) -> Result<(&str, Option<String>), String> {
    let Some(v_pos) = input.rfind('v') else {
        return Ok((input, None));
    };
    let after = &input[v_pos.saturating_add(1)..];
    let before = &input[..v_pos];
    let parts = ArxivVersionParts { before, after };
    if !parts.is_suffix() {
        return Ok((input, None));
    }
    Ok((before, Some(format_arxiv_version(after, RawId(input))?)))
}

fn format_arxiv_version(after: &str, raw: RawId<'_>) -> Result<String, String> {
    let input = raw.0;
    let version_num: u32 = after
        .parse()
        .map_err(|_| format!("malformed arXiv version: {input}"))?;
    if version_num == 0 {
        return Err(format!("malformed arXiv version v0: {input}"));
    }
    Ok(format!("v{version_num}"))
}

fn validate_new_arxiv(base: &str) -> Option<(String, String)> {
    let (yymm, seq) = base.split_once('.')?;
    if yymm.len() != 4 || !yymm.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let month: u32 = yymm[2..4].parse().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }
    if !(4..=5).contains(&seq.len()) || !seq.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((base.to_owned(), base.to_owned()))
}

fn validate_old_arxiv(base: &str) -> Option<(String, String)> {
    let (archive, number) = base.split_once('/')?;
    if archive.is_empty()
        || !archive
            .bytes()
            .all(|b| b.is_ascii_alphabetic() || b == b'-' || b == b'.')
    {
        return None;
    }
    if number.len() != 7 || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let month: u32 = number[2..4].parse().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }
    let normalized = format!("{}/{}", archive.to_ascii_lowercase(), number);
    Some((normalized.clone(), normalized))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_new_and_old_arxiv_ids() {
        assert_eq!(
            parse_arxiv_id("2611.18859"),
            Ok(PaperId::Arxiv {
                canonical: "2611.18859".to_owned(),
                query_id: "2611.18859".to_owned(),
            })
        );
        assert_eq!(
            parse_arxiv_id("arXiv:2611.18859v2"),
            Ok(PaperId::Arxiv {
                canonical: "2611.18859".to_owned(),
                query_id: "2611.18859v2".to_owned(),
            })
        );
        assert_eq!(
            parse_arxiv_id("https://arxiv.org/abs/2203.16684"),
            Ok(PaperId::Arxiv {
                canonical: "2203.16684".to_owned(),
                query_id: "2203.16684".to_owned(),
            })
        );
        assert_eq!(
            parse_arxiv_id("https://arxiv.org/pdf/2203.16684v1.pdf"),
            Ok(PaperId::Arxiv {
                canonical: "2203.16684".to_owned(),
                query_id: "2203.16684v1".to_owned(),
            })
        );
        assert_eq!(
            parse_arxiv_id("hep-th/9901001v1"),
            Ok(PaperId::Arxiv {
                canonical: "hep-th/9901001".to_owned(),
                query_id: "hep-th/9901001v1".to_owned(),
            })
        );
    }

    #[test]
    fn refuses_malformed_arxiv_ids() {
        for bad in [
            "",
            "   ",
            "2613.18859",
            "2611.123",
            "2611.18859v0",
            "../2611.18859",
            "2611.18859?foo=bar",
            "2611.18859#frag",
            "not-an-arxiv-id",
            "hep-th/9913001",
        ] {
            assert!(parse_arxiv_id(bad).is_err(), "should fail: {bad}");
        }
    }

    #[test]
    fn parses_and_normalizes_dois() {
        assert_eq!(
            parse_doi("10.48550/arXiv.2611.18859"),
            Ok(PaperId::Doi {
                canonical: "10.48550/arxiv.2611.18859".to_owned(),
            })
        );
        assert_eq!(
            parse_doi("https://doi.org/10.1145/358916.361990"),
            Ok(PaperId::Doi {
                canonical: "10.1145/358916.361990".to_owned(),
            })
        );
        assert_eq!(
            parse_doi("DOI: 10.1000/182"),
            Ok(PaperId::Doi {
                canonical: "10.1000/182".to_owned(),
            })
        );
    }

    #[test]
    fn refuses_malformed_dois() {
        for bad in [
            "",
            "   ",
            "11.1000/182",
            "10.12/182",
            "10.1000/",
            "10.1000",
            "10.1000/a b",
            "10.1000/../secret",
            "10.1000/abc?x=1",
        ] {
            assert!(parse_doi(bad).is_err(), "should fail: {bad}");
        }
    }
}

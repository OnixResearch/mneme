//! Exact committed UTF-8 selections. All ranges here are half-open byte ranges.

use serde::{Deserialize, Serialize};

pub const MAX_QUOTE: usize = 16 * 1024;
pub const MAX_SOURCE: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Citation {
    pub document: String,
    pub document_revision: String,
    pub workspace_revision: String,
    pub source: String,
    pub source_revision: String,
    pub content_digest: String,
    pub start: u64,
    pub end: u64,
    pub quote_digest: String,
    /// A citation to Markdown never claims preservation of the live HTML/assets.
    pub representation: String,
}

impl Citation {
    pub fn uri(&self) -> String {
        format!(
            "mneme-passage:{}/{}/{}/{}/{}/{}/{}/{}/{}/{}",
            self.document,
            self.document_revision,
            self.workspace_revision,
            self.source,
            self.source_revision,
            self.content_digest,
            self.start,
            self.end,
            self.quote_digest,
            self.representation
        )
    }

    pub fn from_uri(uri: &str) -> Result<Self, String> {
        let fields: Vec<_> = uri
            .strip_prefix("mneme-passage:")
            .ok_or_else(|| "not a passage URI".to_owned())?
            .split('/')
            .collect();
        if fields.len() != 10 {
            return Err("passage URI has an unsupported shape".to_owned());
        }
        let citation = Self {
            document: fields[0].to_owned(),
            document_revision: fields[1].to_owned(),
            workspace_revision: fields[2].to_owned(),
            source: fields[3].to_owned(),
            source_revision: fields[4].to_owned(),
            content_digest: fields[5].to_owned(),
            start: fields[6].parse::<u64>().map_err(|e| e.to_string())?,
            end: fields[7].parse::<u64>().map_err(|e| e.to_string())?,
            quote_digest: fields[8].to_owned(),
            representation: fields[9].to_owned(),
        };
        citation.validate()?;
        Ok(citation)
    }

    pub fn validate(&self) -> Result<(), String> {
        mneme_core::RecordId::from_hex(&self.document).map_err(str::to_owned)?;
        mneme_core::RevisionId::from_hex(&self.document_revision).map_err(str::to_owned)?;
        mneme_core::WorkspaceRevisionId::from_hex(&self.workspace_revision)
            .map_err(str::to_owned)?;
        self.pin()?;
        if self.end <= self.start || self.end - self.start > MAX_QUOTE as u64 {
            return Err("passage must contain 1–16384 UTF-8 bytes".to_owned());
        }
        for digest in [&self.content_digest, &self.quote_digest] {
            if digest.len() != 64
                || !digest
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err("citation digest is not canonical SHA-256 hex".to_owned());
            }
        }
        if !matches!(
            self.representation.as_str(),
            "captured-markdown" | "captured-asciidoc"
        ) {
            return Err("unsupported retained representation".to_owned());
        }
        Ok(())
    }

    pub fn pin(&self) -> Result<mneme_core::SourcePin, String> {
        Ok(mneme_core::SourcePin::new(
            mneme_core::RecordId::from_hex(&self.source).map_err(str::to_owned)?,
            mneme_core::RevisionId::from_hex(&self.source_revision).map_err(str::to_owned)?,
        ))
    }

    // The range slices the in-memory source text; usize is the slicing type.
    #[allow(unknown_lints, usize_in_public_api)]
    pub fn range(&self) -> Result<std::ops::Range<usize>, String> {
        Ok(usize::try_from(self.start).map_err(|e| e.to_string())?
            ..usize::try_from(self.end).map_err(|e| e.to_string())?)
    }

    pub fn checked_quote<'a>(&self, source: &'a str) -> Result<&'a str, String> {
        self.validate()?;
        if mneme_core::ContentDigest::of_source_bytes(source.as_bytes()).to_hex()
            != self.content_digest
        {
            return Err("citation source digest mismatch".to_owned());
        }
        let quote = source
            .get(self.range()?)
            .ok_or_else(|| "passage range is outside UTF-8 boundaries".to_owned())?;
        if mneme_core::ContentDigest::of_source_bytes(quote.as_bytes()).to_hex()
            != self.quote_digest
        {
            return Err("citation quote digest mismatch".to_owned());
        }
        Ok(quote)
    }

    /// Engine spans use inclusive end offsets, unlike this API.
    pub fn engine_span(&self) -> Result<mneme_core::SourceSpan, String> {
        self.validate()?;
        mneme_core::SourceSpan::new(self.start, self.end - 1).map_err(str::to_owned)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub view: String,
    pub view_generation: u64,
    pub workspace_revision: String,
    pub eligibility_generation: u64,
    pub scope: String,
    pub citation: Citation,
}

/// A literal run emitted with source coordinates, not found by searching text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub displayed: std::ops::Range<usize>,
    pub source: std::ops::Range<usize>,
}

/// A map is usable only after checking EVERY literal run against the source.
/// Generated labels, math and unsupported transformations simply have no run.
#[derive(Clone, Debug)]
pub struct SourceMap {
    digest: mneme_core::ContentDigest,
    displayed: String,
    runs: Vec<Run>,
}

impl SourceMap {
    pub fn checked(source: &str, displayed: String, runs: Vec<Run>) -> Result<Self, String> {
        if source.len() > MAX_SOURCE || displayed.len() > MAX_SOURCE || runs.len() > 32768 {
            return Err("source map bound exceeded".to_owned());
        }
        let mut previous_display = 0;
        let mut previous_source = 0;
        for run in &runs {
            if run.displayed.is_empty()
                || run.displayed.start < previous_display
                || run.source.start < previous_source
                || displayed.get(run.displayed.clone()).is_none()
                || displayed.get(run.displayed.clone()) != source.get(run.source.clone())
            {
                return Err("source map is ambiguous, reordered or not byte-faithful".to_owned());
            }
            previous_display = run.displayed.end;
            previous_source = run.source.end;
        }
        Ok(Self {
            digest: mneme_core::ContentDigest::of_source_bytes(source.as_bytes()),
            displayed,
            runs,
        })
    }

    pub fn identity(source: &str) -> Result<Self, String> {
        let runs = if source.is_empty() {
            Vec::new()
        } else {
            vec![Run {
                displayed: 0..source.len(),
                source: 0..source.len(),
            }]
        };
        Self::checked(source, source.to_owned(), runs)
    }

    /// A rendered-part editor shows an exact slice of the committed source.
    /// Normalizing line endings or joining guessed line offsets cannot pass.
    // The range slices the in-memory source text; usize is the slicing type.
    #[allow(unknown_lints, usize_in_public_api)]
    pub fn part(
        source: &str,
        range: std::ops::Range<usize>,
        displayed: &str,
    ) -> Result<Self, String> {
        Self::checked(
            source,
            displayed.to_owned(),
            vec![Run {
                displayed: 0..displayed.len(),
                source: range,
            }],
        )
    }

    // Both ranges slice in-memory text; usize is the slicing type.
    #[allow(unknown_lints, usize_in_public_api)]
    pub fn source_range(
        &self,
        source: &str,
        selected: std::ops::Range<usize>,
    ) -> Result<std::ops::Range<usize>, String> {
        if self.digest != mneme_core::ContentDigest::of_source_bytes(source.as_bytes())
            || selected.is_empty()
            || self.displayed.get(selected.clone()).is_none()
        {
            return Err("stale or invalid rendered selection".to_owned());
        }
        let mut next = selected.start;
        let mut start = None;
        let mut end = None;
        for run in &self.runs {
            if run.displayed.end <= next || run.displayed.start >= selected.end {
                continue;
            }
            if run.displayed.start > next {
                return Err("selection crosses generated/unmapped text".to_owned());
            }
            let first = run.source.start + next - run.displayed.start;
            if end.is_some_and(|previous| previous != first) {
                return Err(
                    "selection crosses noncontiguous source runs; select captured source instead"
                        .to_owned(),
                );
            }
            let until = run.displayed.end.min(selected.end);
            start.get_or_insert(first);
            end = Some(run.source.start + until - run.displayed.start);
            next = until;
            if next == selected.end {
                break;
            }
        }
        match (start, end) {
            (Some(start), Some(end))
                if next == selected.end && source.get(start..end).is_some() =>
            {
                Ok(start..end)
            }
            _ => Err("selection has no unambiguous checked source range".to_owned()),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Opened {
    pub citation: Citation,
    pub selected_revision: String,
    pub generation: u64,
    pub scope: String,
    pub source: String,
    pub quote: String,
    pub source_url: Option<String>,
    pub captured: Option<String>,
}

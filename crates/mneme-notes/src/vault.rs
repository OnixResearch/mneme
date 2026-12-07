//! The per-revision note index of one vault scope.
//!
//! One index is built from one [`Catalog`](crate::ports::Catalog) and serves
//! the vault listing, link resolution, outgoing links, backlinks and search for
//! that committed revision without another storage read. It is a rebuildable
//! projection labelled with its [`CatalogKey`](crate::ports::CatalogKey);
//! nothing in it is a second source of truth. Its [`delta`] module updates it
//! from the notes one later commit changed, [`scan`] compares a
//! folder of note files with it, [`sync`] recognises what file-sync tools
//! leave in such a folder, and [`properties`] reads and writes the properties
//! it records for each note.

pub mod calendar;
pub mod delta;
pub mod imports;
pub mod plugins;
pub mod properties;
pub mod scan;
pub mod sync;
pub mod templates;

/// Notes one index holds at most. A larger scope is indexed up to the bound
/// and every report built from it says that it is incomplete.
pub const INDEX_NOTE_LIMIT: usize = 100_000;

/// Source bytes of one note parsed for links and search. A larger source is
/// skipped with a stated reason, so reports that depend on it are labelled
/// incomplete instead of treating the note as linkless.
pub const INDEX_SOURCE_LIMIT: usize = 512 * 1024;

/// Recognized-text bytes of one note's media searched in total. A text beyond
/// the bound is kept with a stated reason, so a search that depends on it is
/// labelled incomplete.
pub const RECOGNIZED_SOURCE_LIMIT: usize = 512 * 1024;

/// One note as the vault lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteSummary {
    pub document: mneme_core::RecordId,
    pub title: String,
    /// The logical path, or `<document-id>` when the document has none.
    pub path: String,
    pub pending_draft: bool,
}

/// What the index derived from one note's committed source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Body {
    /// The source was parsed: its text, a lowercase copy for search, its
    /// outgoing wiki links, the block ids it names and its block references.
    Indexed {
        text: String,
        lower: String,
        links: Vec<crate::linking::WikiLink>,
        markers: crate::linking::blocks::Markers,
        references: Vec<crate::linking::blocks::Reference>,
    },
    /// The source was not parsed, for the stated reason.
    Skipped(String),
}

/// One recognized text of a medium a note references, as indexed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Recognized {
    pub(crate) text: crate::ports::RecognizedText,
    /// A lowercase copy of the content for search, or why it is not searched.
    pub(crate) lower: Result<String, String>,
}

/// One indexed note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) summary: NoteSummary,
    /// The logical path links resolve against, when the document has one.
    pub(crate) path: Option<String>,
    /// The normalized title: the listing and backlink order key.
    pub(crate) title_key: String,
    pub(crate) lower_title: String,
    pub(crate) lower_path: String,
    pub(crate) body: Body,
    /// The digest of the committed source bytes, when they were readable.
    pub(crate) digest: Option<mneme_core::ContentDigest>,
    /// The note's tags, lowercase, when its source was parsed.
    pub(crate) tags: Vec<String>,
    /// The note's aliases, as authored, when its source was parsed.
    pub(crate) aliases: Vec<String>,
    /// The note's properties, when its source was parsed.
    pub(crate) properties: Vec<properties::Property>,
    /// Whether the parsed source holds an unfinished git merge.
    pub(crate) is_unmerged: bool,
    /// Recognized text of the media the note references.
    pub(crate) recognized: Vec<Recognized>,
}

/// The outgoing links and backlinks of one note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkReport {
    pub outgoing: Vec<crate::linking::NoteLink>,
    /// Why this note's own source produced no outgoing links, when it was not
    /// parsed. An unreadable source is never evidence of a note without links.
    pub outgoing_unavailable: Option<String>,
    /// Notes linking here, in title order.
    pub backlinks: Vec<NoteSummary>,
    /// This note's references to blocks and where each leads at this revision.
    pub blocks: Vec<crate::linking::blocks::Checked>,
    /// Other notes whose source was parsed for links.
    pub scanned: usize,
    /// Notes in the authorized scope at the indexed revision.
    pub total_in_scope: usize,
    /// Other notes whose source was not parsed, with the reason.
    pub skipped: Vec<String>,
    /// Set when the scope held more notes than the index bound.
    pub truncated: bool,
    /// Set when every other note in the scope was parsed.
    pub exhaustive: bool,
}

/// The note index of one scope at one committed revision.
///
/// Every structure is shared behind an [`Arc`](std::sync::Arc): cloning an
/// index copies pointers, not note bodies, and an index updated from a delta
/// shares every entry and derived structure the delta left unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteIndex {
    key: crate::ports::CatalogKey,
    entries: delta::Entries,
    positions: std::sync::Arc<std::collections::BTreeMap<mneme_core::RecordId, usize>>,
    resolver: std::sync::Arc<crate::linking::Resolver>,
    /// Positions of the notes linking to each target, in backlink order.
    backlinks: std::sync::Arc<std::collections::BTreeMap<mneme_core::RecordId, Vec<usize>>>,
    /// The notes holding each block id, by the id in ASCII lowercase, for
    /// references such as `((id))` that name no note.
    block_owners: std::sync::Arc<std::collections::BTreeMap<String, Vec<mneme_core::RecordId>>>,
    /// What each note's entry depends on beyond its own source: the media
    /// records it reads recognized text through, and its draft flag.
    dependents: std::sync::Arc<delta::Dependents>,
    /// Notes in the catalog beyond [`INDEX_NOTE_LIMIT`].
    omitted: usize,
    /// The bound this index holds notes up to: [`INDEX_NOTE_LIMIT`] unless
    /// built with [`NoteIndex::build_with_limit`].
    limit: usize,
}

impl NoteIndex {
    /// Index one catalog.
    pub fn build(catalog: crate::ports::Catalog) -> NoteIndex {
        NoteIndex::build_bounded(catalog, INDEX_NOTE_LIMIT)
    }

    /// Index one catalog holding at most `limit` notes; deltas applied to
    /// the index keep the same bound. A smaller bound exercises the
    /// behaviour of a scope beyond [`INDEX_NOTE_LIMIT`] without that many
    /// notes; a bound above [`INDEX_NOTE_LIMIT`] is lowered to it.
    pub fn build_with_limit(catalog: crate::ports::Catalog, limit: u32) -> NoteIndex {
        let limit =
            usize::try_from(limit).map_or(INDEX_NOTE_LIMIT, |limit| limit.min(INDEX_NOTE_LIMIT));
        NoteIndex::build_bounded(catalog, limit)
    }

    fn build_bounded(catalog: crate::ports::Catalog, limit: usize) -> NoteIndex {
        let crate::ports::Catalog { key, notes } = catalog;
        let total = notes.len();
        let mut entries: Vec<Entry> = notes.into_iter().map(entry).collect();
        entries.sort_by(listing_order);
        entries.truncate(limit);
        let omitted = total.saturating_sub(entries.len());
        let entries = delta::Entries::new(entries.into_iter().map(std::sync::Arc::new).collect());
        let dependents = delta::Dependents::of(&entries);
        NoteIndex::from_entries(key, entries, omitted, limit, dependents)
    }

    /// The committed state this index describes.
    pub fn key(&self) -> &crate::ports::CatalogKey {
        &self.key
    }

    /// The notes whose committed source references `media`, in listing order.
    pub fn referencing(&self, media: mneme_core::SourcePin) -> Vec<&NoteSummary> {
        self.entries
            .iter()
            .filter(|entry| match &entry.body {
                Body::Indexed { text, .. } => crate::linking::media::references(text)
                    .iter()
                    .any(|reference| reference.names(media)),
                Body::Skipped(_) => false,
            })
            .map(|entry| &entry.summary)
            .collect()
    }

    /// Notes in the authorized scope, including any beyond the index bound.
    #[allow(unknown_lints, usize_in_public_api)] // the count mirrors collection lengths
    pub fn total(&self) -> usize {
        self.entries.len().saturating_add(self.omitted)
    }

    /// Whether the scope held more notes than the index bound.
    pub fn is_truncated(&self) -> bool {
        self.omitted > 0
    }

    /// Every indexed note in listing order: normalized title, path, identity.
    pub fn notes(&self) -> impl Iterator<Item = &NoteSummary> {
        self.entries.iter().map(|entry| &entry.summary)
    }

    /// One indexed note.
    pub fn note(&self, document: mneme_core::RecordId) -> Option<&NoteSummary> {
        self.entry(document).map(|entry| &entry.summary)
    }

    /// The format a new note defaults to: Markdown when more than half of the
    /// indexed notes are Markdown, otherwise AsciiDoc.
    pub fn preferred_format(&self) -> crate::Format {
        let markdown = self
            .entries
            .iter()
            .filter(|entry| {
                crate::Format::of_path(entry.path.as_deref().unwrap_or_default())
                    == crate::Format::Markdown
                    && !entry
                        .path
                        .as_deref()
                        .is_some_and(crate::vault::templates::is_path)
            })
            .count();
        if markdown.saturating_mul(2) > self.entries.len() {
            crate::Format::Markdown
        } else {
            crate::Format::AsciiDoc
        }
    }

    /// One note's properties; none when its source was not parsed.
    pub fn properties(&self, document: mneme_core::RecordId) -> &[properties::Property] {
        self.entry(document)
            .map_or(&[], |entry| entry.properties.as_slice())
    }

    /// One note's tags, lowercase; none when its source was not parsed.
    pub fn note_tags(&self, document: mneme_core::RecordId) -> &[String] {
        self.entry(document)
            .map_or(&[], |entry| entry.tags.as_slice())
    }

    /// One note's aliases, as authored; none when its source was not parsed.
    pub fn aliases(&self, document: mneme_core::RecordId) -> &[String] {
        self.entry(document)
            .map_or(&[], |entry| entry.aliases.as_slice())
    }

    /// Every resolved link between two different notes, as (source, target).
    pub fn link_pairs(&self) -> Vec<(mneme_core::RecordId, mneme_core::RecordId)> {
        self.backlinks
            .iter()
            .flat_map(|(target, sources)| {
                sources
                    .iter()
                    .filter_map(|position| self.entries.get(*position))
                    .map(move |source| (source.summary.document, *target))
            })
            .filter(|(source, target)| source != target)
            .collect()
    }

    /// The indexed note at a logical path.
    pub fn at_path(&self, path: &str) -> Option<&NoteSummary> {
        self.entries
            .iter()
            .find(|entry| entry.path.as_deref() == Some(path))
            .map(|entry| &entry.summary)
    }

    /// Whether `document` lives under the vault's templates folder.
    pub fn is_template(&self, document: mneme_core::RecordId) -> bool {
        self.entry(document)
            .and_then(|entry| entry.path.as_deref())
            .is_some_and(crate::vault::templates::is_path)
    }

    /// Notes whose committed source holds an unfinished git merge, in listing
    /// order.
    pub fn unmerged(&self) -> Vec<&NoteSummary> {
        self.entries
            .iter()
            .filter(|entry| {
                entry.is_unmerged
                    && !entry
                        .path
                        .as_deref()
                        .is_some_and(crate::vault::templates::is_path)
            })
            .map(|entry| &entry.summary)
            .collect()
    }

    /// The committed source of one indexed note, when it was parsed.
    pub fn source(&self, document: mneme_core::RecordId) -> Option<&str> {
        match &self.entry(document)?.body {
            Body::Indexed { text, .. } => Some(text.as_str()),
            Body::Skipped(_) => None,
        }
    }

    /// Every tag of the indexed notes with how many notes carry it, most used
    /// first, then by name.
    pub fn tags(&self) -> Vec<(String, u32)> {
        let mut counts: std::collections::BTreeMap<&str, u32> = std::collections::BTreeMap::new();
        for tag in self
            .entries
            .iter()
            .filter(|entry| {
                !entry
                    .path
                    .as_deref()
                    .is_some_and(crate::vault::templates::is_path)
            })
            .flat_map(|entry| entry.tags.iter())
        {
            let count = counts.entry(tag.as_str()).or_insert(0);
            *count = count.saturating_add(1);
        }
        let mut tags: Vec<(String, u32)> = counts
            .into_iter()
            .map(|(tag, count)| (tag.to_owned(), count))
            .collect();
        tags.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
        tags
    }

    /// The indexed notes that carry `tag`, compared without letter case and a
    /// leading `#`, in listing order.
    pub fn tagged(&self, tag: &str) -> Vec<&NoteSummary> {
        let tag = tag.trim().trim_start_matches('#').to_lowercase();
        self.entries
            .iter()
            .filter(|entry| {
                entry.tags.contains(&tag)
                    && !entry
                        .path
                        .as_deref()
                        .is_some_and(crate::vault::templates::is_path)
            })
            .map(|entry| &entry.summary)
            .collect()
    }

    /// Resolve one link target against every indexed note.
    pub fn resolve(&self, target: &str) -> crate::linking::Resolution {
        self.resolver.resolve(target)
    }

    /// The block ids one indexed note names, when its source was parsed.
    pub fn markers(
        &self,
        document: mneme_core::RecordId,
    ) -> Option<&crate::linking::blocks::Markers> {
        match &self.entry(document)?.body {
            Body::Indexed { markers, .. } => Some(markers),
            Body::Skipped(_) => None,
        }
    }

    /// Where a block reference made by the note `from` leads: `[[#^id]]`
    /// names `from` itself, `[[Note#^id]]` resolves the note as links do, and
    /// `((id))` leads to a block only when exactly one note holds the id.
    pub fn find_block(
        &self,
        from: mneme_core::RecordId,
        reference: &crate::linking::blocks::Reference,
    ) -> crate::linking::blocks::Found {
        let document = match reference.kind {
            crate::linking::blocks::ReferenceKind::Uuid => {
                match self
                    .block_owners
                    .get(&reference.id.to_ascii_lowercase())
                    .map(Vec::as_slice)
                {
                    Some([only]) => *only,
                    Some([]) | None => return crate::linking::blocks::Found::Missing,
                    Some(_) => return crate::linking::blocks::Found::Ambiguous,
                }
            }
            crate::linking::blocks::ReferenceKind::Link
            | crate::linking::blocks::ReferenceKind::Embed => {
                if reference.note.is_empty() {
                    from
                } else {
                    match self.resolver.resolve(&reference.note) {
                        crate::linking::Resolution::Resolved(document) => document,
                        crate::linking::Resolution::Unresolved => {
                            return crate::linking::blocks::Found::Note(
                                crate::linking::LinkProblem::Unresolved,
                            );
                        }
                        crate::linking::Resolution::Ambiguous => {
                            return crate::linking::blocks::Found::Note(
                                crate::linking::LinkProblem::Ambiguous,
                            );
                        }
                    }
                }
            }
        };
        self.markers(document)
            .and_then(|markers| markers.find(&reference.id))
            .map_or(crate::linking::blocks::Found::Missing, |marker| {
                crate::linking::blocks::Found::Block {
                    document,
                    lines: marker.lines.clone(),
                }
            })
    }

    /// The outgoing links and backlinks of one indexed note.
    pub fn links(&self, document: mneme_core::RecordId) -> Option<LinkReport> {
        let entry = self.entry(document)?;
        let (outgoing, outgoing_unavailable, blocks) = match &entry.body {
            Body::Indexed {
                links, references, ..
            } => (
                links
                    .iter()
                    .map(|link| crate::linking::NoteLink::resolve(link, &self.resolver))
                    .collect(),
                None,
                references
                    .iter()
                    .map(|reference| crate::linking::blocks::Checked {
                        found: self.find_block(document, reference),
                        reference: reference.clone(),
                    })
                    .collect(),
            ),
            Body::Skipped(reason) => (Vec::new(), Some(reason.clone()), Vec::new()),
        };
        let backlinks = self
            .backlinks
            .get(&document)
            .map(|positions| {
                positions
                    .iter()
                    .filter_map(|position| self.entries.get(*position))
                    .filter(|source| {
                        !source
                            .path
                            .as_deref()
                            .is_some_and(crate::vault::templates::is_path)
                    })
                    .map(|source| source.summary.clone())
                    .collect()
            })
            .unwrap_or_default();
        let skipped: Vec<String> = self
            .ordinary_entries()
            .filter(|other| other.summary.document != document)
            .filter_map(|other| match &other.body {
                Body::Skipped(reason) => Some(format!("{}: {reason}", other.summary.title)),
                Body::Indexed { .. } => None,
            })
            .collect();
        let others = self
            .ordinary_entries()
            .filter(|entry| entry.summary.document != document)
            .count();
        let total_in_scope = self.ordinary_entries().count();
        let is_truncated = self.is_truncated();
        Some(LinkReport {
            outgoing,
            outgoing_unavailable,
            backlinks,
            blocks,
            scanned: others.saturating_sub(skipped.len()),
            total_in_scope,
            exhaustive: skipped.is_empty() && !is_truncated,
            skipped,
            truncated: is_truncated,
        })
    }

    /// Case-insensitive, whole-word mentions of this note in other committed
    /// sources, excluding links and code and returning at most the declared cap.
    #[allow(unknown_lints, usize_in_public_api)] // counts and byte offsets mirror source positions
    pub fn unlinked_occurrences(
        &self,
        document: mneme_core::RecordId,
    ) -> Option<crate::linking::mentions::ScanReport> {
        let target = self.entry(document)?;
        let mut terms = Vec::with_capacity(target.aliases.len().saturating_add(1));
        terms.push(target.summary.title.clone());
        terms.extend(target.aliases.iter().cloned());
        let mut normalized = std::collections::BTreeSet::new();
        terms.retain(|term| normalized.insert(term.to_lowercase()));
        let mut occurrences = Vec::with_capacity(crate::linking::mentions::MENTION_LIMIT);
        let mut skipped = Vec::with_capacity(self.entries.len());
        let mut scanned = 0_usize;
        let mut is_truncated = false;
        for entry in &self.entries {
            if entry.summary.document == document {
                continue;
            }
            match &entry.body {
                Body::Skipped(reason) => {
                    skipped.push(format!("{}: {reason}", entry.summary.title));
                }
                Body::Indexed { text, .. } => {
                    scanned = scanned.saturating_add(1);
                    let remaining =
                        crate::linking::mentions::MENTION_LIMIT.saturating_sub(occurrences.len());
                    let found = crate::linking::mentions::scan_source(
                        crate::linking::mentions::ScanInput {
                            note: &entry.summary,
                            source: text,
                            format: crate::Format::of_path(
                                entry.path.as_deref().unwrap_or_default(),
                            ),
                            terms: &terms,
                            revision: self.key.revision,
                            source_digest: entry.digest.unwrap_or_else(|| {
                                mneme_core::ContentDigest::of_source_bytes(text.as_bytes())
                            }),
                            limit: remaining.saturating_add(1),
                        },
                    );
                    if found.len() > remaining {
                        occurrences.extend(found.into_iter().take(remaining));
                        is_truncated = true;
                        break;
                    }
                    occurrences.extend(found);
                }
            }
            if is_truncated {
                break;
            }
        }
        let is_exhaustive = skipped.is_empty() && !self.is_truncated() && !is_truncated;
        Some(crate::linking::mentions::ScanReport {
            target: document,
            occurrences,
            scanned,
            total_in_scope: self.total(),
            skipped,
            truncated: is_truncated,
            exhaustive: is_exhaustive,
        })
    }

    /// The captures notes reference that carry recognized text, each once.
    pub fn recognized_media(&self) -> std::collections::BTreeSet<mneme_core::SourcePin> {
        self.entries
            .iter()
            .flat_map(|entry| entry.recognized.iter().map(|known| known.text.media))
            .collect()
    }

    /// Every indexed note, for the search and listing modules.
    pub(crate) fn entries(&self) -> &delta::Entries {
        &self.entries
    }

    fn ordinary_entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|entry| {
            !entry
                .path
                .as_deref()
                .is_some_and(crate::vault::templates::is_path)
        })
    }

    fn entry(&self, document: mneme_core::RecordId) -> Option<&Entry> {
        self.positions
            .get(&document)
            .and_then(|position| self.entries.get(*position))
    }

    /// Derive positions, link names and backlinks from sorted entries.
    fn from_entries(
        key: crate::ports::CatalogKey,
        entries: delta::Entries,
        omitted: usize,
        limit: usize,
        dependents: delta::Dependents,
    ) -> NoteIndex {
        let positions = entries
            .iter()
            .enumerate()
            .map(|(position, entry)| (entry.summary.document, position))
            .collect();
        let resolver =
            crate::linking::Resolver::from_names_and_aliases(entries.iter().map(|entry| {
                (
                    entry.summary.document,
                    entry.summary.title.as_str(),
                    entry.path.as_deref(),
                    entry.aliases.as_slice(),
                )
            }));
        let backlinks = backlinks(&entries, &resolver);
        let block_owners = block_owners(&entries);
        NoteIndex {
            key,
            entries,
            positions: std::sync::Arc::new(positions),
            resolver: std::sync::Arc::new(resolver),
            backlinks: std::sync::Arc::new(backlinks),
            block_owners: std::sync::Arc::new(block_owners),
            dependents: std::sync::Arc::new(dependents),
            omitted,
            limit,
        }
    }
}

/// Index one catalog note: parse its source unless it is unreadable or over
/// the source bound.
fn entry(note: crate::ports::CatalogNote) -> Entry {
    let crate::ports::CatalogNote {
        document,
        title,
        path,
        text,
        has_draft,
        recognized: texts,
    } = note;
    let display_path = path.clone().unwrap_or_else(|| format!("<{document}>"));
    let format = crate::Format::of_path(path.as_deref().unwrap_or_default());
    let digest = match &text {
        crate::ports::NoteText::Text(text) => {
            Some(mneme_core::ContentDigest::of_source_bytes(text.as_bytes()))
        }
        crate::ports::NoteText::Unavailable(_) => None,
    };
    let (tags, properties, is_unmerged) = match &text {
        crate::ports::NoteText::Text(text) if text.len() <= INDEX_SOURCE_LIMIT => (
            crate::linking::tags::of_source(text, format),
            properties::of_source(text, format),
            sync::has_merge_markers(text, format),
        ),
        crate::ports::NoteText::Text(_) | crate::ports::NoteText::Unavailable(_) => {
            (Vec::new(), Vec::new(), false)
        }
    };
    let aliases = aliases(&properties);
    let body = match text {
        crate::ports::NoteText::Text(text) if text.len() > INDEX_SOURCE_LIMIT => {
            Body::Skipped("exceeds the index byte bound".to_owned())
        }
        crate::ports::NoteText::Text(text) => Body::Indexed {
            lower: text.to_lowercase(),
            links: crate::linking::wiki_links(&text, format),
            markers: crate::linking::blocks::markers(&text, format),
            references: crate::linking::blocks::references(&text, format),
            text,
        },
        crate::ports::NoteText::Unavailable(reason) => Body::Skipped(reason),
    };
    Entry {
        title_key: crate::linking::normalize(&title),
        lower_title: title.to_lowercase(),
        lower_path: display_path.to_lowercase(),
        summary: NoteSummary {
            document,
            title,
            path: display_path,
            pending_draft: has_draft,
        },
        path,
        body,
        digest,
        tags,
        aliases,
        properties,
        is_unmerged,
        recognized: recognized(texts),
    }
}

/// Index recognized texts in order until their content reaches
/// [`RECOGNIZED_SOURCE_LIMIT`]; later texts keep the reason they are not
/// searched.
fn recognized(texts: Vec<crate::ports::RecognizedText>) -> Vec<Recognized> {
    let mut remaining = RECOGNIZED_SOURCE_LIMIT;
    let mut indexed = Vec::with_capacity(texts.len());
    for text in texts {
        let lower = match &text.content {
            crate::ports::NoteText::Text(content) if content.len() <= remaining => {
                remaining = remaining.saturating_sub(content.len());
                Ok(content.to_lowercase())
            }
            crate::ports::NoteText::Text(_) => {
                Err("recognized text exceeds the index byte bound".to_owned())
            }
            crate::ports::NoteText::Unavailable(reason) => Err(reason.clone()),
        };
        indexed.push(Recognized { text, lower });
    }
    indexed
}

/// The property values a note answers to; a parsed list contributes each item.
fn aliases(properties: &[properties::Property]) -> Vec<String> {
    let Some(property) = properties::value_of(properties, "aliases") else {
        return Vec::new();
    };
    let values: Vec<String> = match property.kind {
        properties::Kind::List => property
            .value
            .split(", ")
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .collect(),
        properties::Kind::Text
        | properties::Kind::Number
        | properties::Kind::Date
        | properties::Kind::Checkbox
        | properties::Kind::Link => {
            let value = property.value.trim();
            if value.is_empty() {
                Vec::new()
            } else {
                vec![value.to_owned()]
            }
        }
    };
    values
}

/// The notes holding each block id, by the id in ASCII lowercase.
fn block_owners(
    entries: &delta::Entries,
) -> std::collections::BTreeMap<String, Vec<mneme_core::RecordId>> {
    let mut owners: std::collections::BTreeMap<String, Vec<mneme_core::RecordId>> =
        std::collections::BTreeMap::new();
    for entry in entries {
        let Body::Indexed { markers, .. } = &entry.body else {
            continue;
        };
        for marker in &markers.found {
            owners
                .entry(marker.id.to_ascii_lowercase())
                .or_default()
                .push(entry.summary.document);
        }
    }
    owners
}

/// The vault listing order: normalized title, then path, then identity.
fn listing_order(left: &Entry, right: &Entry) -> std::cmp::Ordering {
    left.title_key
        .cmp(&right.title_key)
        .then_with(|| {
            left.path
                .as_deref()
                .unwrap_or_default()
                .cmp(right.path.as_deref().unwrap_or_default())
        })
        .then_with(|| {
            left.summary
                .document
                .to_hex()
                .cmp(&right.summary.document.to_hex())
        })
}

/// For every resolved link target, the notes linking to it in backlink order:
/// normalized title, then identity. A note never lists itself.
fn backlinks(
    entries: &delta::Entries,
    resolver: &crate::linking::Resolver,
) -> std::collections::BTreeMap<mneme_core::RecordId, Vec<usize>> {
    let mut inbound: std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeSet<usize>,
    > = std::collections::BTreeMap::new();
    for (position, source) in entries.iter().enumerate() {
        let Body::Indexed { links, .. } = &source.body else {
            continue;
        };
        for link in links {
            if let crate::linking::Resolution::Resolved(target) = resolver.resolve(&link.target)
                && target != source.summary.document
            {
                inbound.entry(target).or_default().insert(position);
            }
        }
    }
    inbound
        .into_iter()
        .map(|(target, sources)| {
            let mut sources: Vec<usize> = sources.into_iter().collect();
            sources.sort_by(|left, right| backlink_order(entries, *left, *right));
            (target, sources)
        })
        .collect()
}

fn backlink_order(entries: &delta::Entries, left: usize, right: usize) -> std::cmp::Ordering {
    match (entries.get(left), entries.get(right)) {
        (Some(left), Some(right)) => left.title_key.cmp(&right.title_key).then_with(|| {
            left.summary
                .document
                .to_hex()
                .cmp(&right.summary.document.to_hex())
        }),
        _ => left.cmp(&right),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn key(revision: u8) -> crate::ports::CatalogKey {
        crate::ports::CatalogKey {
            revision: mneme_core::WorkspaceRevisionId::from_bytes([revision; 16]),
            generation: 1,
            scope: mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "default")
                .expect("scope"),
        }
    }

    pub(crate) fn id(byte: u8) -> mneme_core::RecordId {
        mneme_core::RecordId::from_bytes([byte; 16])
    }

    #[test]
    fn a_medium_lists_what_references_it_in_listing_order() {
        let pin = mneme_core::SourcePin::new(
            mneme_core::RecordId::from_bytes([9; 16]),
            mneme_core::RevisionId::from_bytes([9; 16]),
        );
        let target = crate::linking::media::target(crate::linking::media::Medium::Audio, pin);
        let index = index(vec![
            note(3, "Zeta memo", &format!("![Memo]({target})")),
            note(2, "Alpha memo", &format!("audio::{target}[Memo]")),
            note(4, "Other", "no media here"),
        ]);
        let titles: Vec<&str> = index
            .referencing(pin)
            .iter()
            .map(|note| note.title.as_str())
            .collect();
        assert_eq!(titles, vec!["Alpha memo", "Zeta memo"]);
    }

    pub(crate) fn note(byte: u8, title: &str, text: &str) -> crate::ports::CatalogNote {
        crate::ports::CatalogNote {
            document: id(byte),
            title: title.to_owned(),
            path: Some(format!("{}.adoc", crate::linking::slug(title))),
            text: crate::ports::NoteText::Text(text.to_owned()),
            has_draft: false,
            recognized: Vec::new(),
        }
    }

    pub(crate) fn index(notes: Vec<crate::ports::CatalogNote>) -> NoteIndex {
        NoteIndex::build(crate::ports::Catalog { key: key(1), notes })
    }

    fn titles(summaries: &[NoteSummary]) -> Vec<&str> {
        summaries.iter().map(|note| note.title.as_str()).collect()
    }

    #[test]
    fn listing_is_ordered_by_normalized_title_then_path_then_identity() {
        let index = index(vec![
            note(3, "beta", ""),
            note(2, "  alpha ", ""),
            note(1, "Alpha", ""),
        ]);
        let listed: Vec<&str> = index.notes().map(|note| note.title.as_str()).collect();
        // Equal normalized titles and paths fall back to the identity order.
        assert_eq!(listed, vec!["Alpha", "  alpha ", "beta"]);
        assert_eq!(index.total(), 3);
        assert!(!index.is_truncated());
    }

    #[test]
    fn backlinks_are_exhaustive_resolved_and_never_self() {
        let index = index(vec![
            note(1, "Alpha", "= Alpha\n\n[[Alpha]] [[Missing]]\n"),
            note(2, "Beta", "[[alpha]]\n"),
            note(3, "Gamma", "[[ALPHA|first note]] [[Beta]]\n"),
            note(4, "Delta", "----\n[[Alpha]]\n----\n"),
        ]);
        let alpha = index.links(id(1)).expect("alpha");
        assert_eq!(titles(&alpha.backlinks), vec!["Beta", "Gamma"]);
        assert!(alpha.exhaustive);
        assert_eq!(alpha.scanned, 3);
        assert_eq!(alpha.total_in_scope, 4);
        assert_eq!(alpha.outgoing.len(), 2);
        assert_eq!(alpha.outgoing[0].resolved, Some(id(1)));
        assert_eq!(
            alpha.outgoing[1].problem,
            Some(crate::linking::LinkProblem::Unresolved)
        );
        let beta = index.links(id(2)).expect("beta");
        assert_eq!(titles(&beta.backlinks), vec!["Gamma"]);
        assert!(index.links(id(9)).is_none());
    }

    #[test]
    fn aliases_from_markdown_lists_and_asciidoc_values_resolve_and_link_back() {
        let index = index(vec![
            markdown_note(
                1,
                "Garden plan",
                "---\naliases:\n  - Herb notes\n  - Kitchen garden\n---\n",
            ),
            note(2, "Old title", "= Old title\n:aliases: Herb journal\n\n"),
            note(3, "Source", "See [[HERB NOTES]] and [[Herb journal]].\n"),
            note(4, "Herb journal", ""),
        ]);
        assert_eq!(
            index.resolve("herb notes"),
            crate::linking::Resolution::Resolved(id(1))
        );
        assert_eq!(
            index.resolve("HERB JOURNAL"),
            crate::linking::Resolution::Ambiguous,
            "an alias that collides with a title is not guessed"
        );
        assert_eq!(
            titles(&index.links(id(1)).expect("garden").backlinks),
            vec!["Source"]
        );
        assert_eq!(index.aliases(id(1)), &["Herb notes", "Kitchen garden"]);
        assert_eq!(index.aliases(id(2)), &["Herb journal"]);
    }

    #[test]
    fn mention_scan_uses_aliases_and_reports_capped_results() {
        let prose = (0..=crate::linking::mentions::MENTION_LIMIT)
            .map(|_| "Herb notes")
            .collect::<Vec<_>>()
            .join(" ");
        let index = index(vec![
            markdown_note(1, "Garden plan", "---\naliases: [Herb notes]\n---\n"),
            markdown_note(2, "Source", &prose),
        ]);
        let report = index.unlinked_occurrences(id(1)).expect("mentions");
        assert_eq!(
            report.occurrences.len(),
            crate::linking::mentions::MENTION_LIMIT
        );
        assert!(report.truncated);
        assert!(!report.exhaustive);
        assert_eq!(report.occurrences[0].note.document, id(2));
        assert_eq!(report.occurrences[0].line, 1);
        assert_eq!(report.occurrences[0].text, "Herb notes");
    }

    /// `note` at a Markdown path.
    pub(crate) fn markdown_note(byte: u8, title: &str, text: &str) -> crate::ports::CatalogNote {
        let mut note = note(byte, title, text);
        note.path = Some(format!("{}.md", crate::linking::slug(title)));
        note
    }

    #[test]
    fn each_note_links_in_its_own_format_and_the_majority_format_is_preferred() {
        let source = "[[Lyon, France]]\n----\n[[Nice]]\n----\n";
        let mixed = index(vec![
            markdown_note(1, "Paris", source),
            note(2, "Lyon, France", source),
            note(3, "Nice", ""),
        ]);
        let paris = mixed.links(id(1)).expect("paris");
        let targets: Vec<_> = paris.outgoing.iter().map(|link| link.resolved).collect();
        assert_eq!(targets, vec![Some(id(2)), Some(id(3))]);
        let lyon = mixed.links(id(2)).expect("lyon");
        assert!(lyon.outgoing.is_empty(), "AsciiDoc anchor and listing");
        assert_eq!(titles(&lyon.backlinks), vec!["Paris"]);
        assert_eq!(mixed.preferred_format(), crate::Format::AsciiDoc);
        let mostly_markdown = index(vec![
            markdown_note(1, "Paris", ""),
            markdown_note(2, "Lyon", ""),
            note(3, "Nice", ""),
        ]);
        assert_eq!(mostly_markdown.preferred_format(), crate::Format::Markdown);
        assert_eq!(
            index(Vec::new()).preferred_format(),
            crate::Format::AsciiDoc
        );
    }

    #[test]
    fn tags_are_counted_across_the_index_and_select_what_carries_them() {
        let index = index(vec![
            markdown_note(1, "Plan", "---\ntags: [garden]\n---\nSow #beans.\n"),
            markdown_note(2, "Beans", "#Beans and #garden"),
            note(3, "Asciidoc", "= A\n:tags: garden\n"),
        ]);
        assert_eq!(
            index.tags(),
            vec![("garden".to_owned(), 3), ("beans".to_owned(), 2)]
        );
        let tagged: Vec<&str> = index
            .tagged("#Beans")
            .iter()
            .map(|note| note.title.as_str())
            .collect();
        assert_eq!(tagged, vec!["Beans", "Plan"]);
        assert_eq!(index.source(id(2)), Some("#Beans and #garden"));
    }

    #[test]
    fn templates_stay_openable_but_leave_note_views_search_and_graph() {
        let mut template = markdown_note(
            1,
            "Daily",
            "---\ntags: [daily]\n---\nneedle from template\n",
        );
        template.path = Some("templates/Daily.md".to_owned());
        let ordinary = note(2, "Project", "= Project\n\nneedle from note\n");
        let index = index(vec![template, ordinary]);
        assert!(index.is_template(id(1)));
        assert_eq!(
            index.note(id(1)).map(|note| note.title.as_str()),
            Some("Daily")
        );
        assert!(index.tags().is_empty());
        assert!(index.tagged("daily").is_empty());
        let view = crate::listing::query::parse("from: #daily\n").expect("view");
        assert!(crate::listing::query::run(&index, &view).rows.is_empty());
        let search = crate::search::run(&index, "needle", 20).expect("search");
        assert_eq!(search.hits.len(), 1);
        assert_eq!(search.hits[0].note.document, id(2));
        assert_eq!(search.scanned, 1);
        assert_eq!(
            crate::listing::graph::whole(&index, &crate::listing::graph::Lens::unfiltered()).total,
            1
        );
        assert_eq!(
            crate::listing::ranking::summaries(&index, "Daily")[0].document,
            id(1),
            "the switcher still opens templates"
        );
    }

    #[test]
    fn date_only_wikilinks_resolve_to_nested_daily_note_paths() {
        let source = markdown_note(1, "Source", "[[2026-11-15]]\n");
        let mut daily = markdown_note(2, "2026-11-15", "# 2026-11-15\n");
        daily.path = Some("journal/2026-11-15.md".to_owned());
        let index = index(vec![source, daily]);
        let links = index.links(id(1)).expect("source");
        assert_eq!(links.outgoing.len(), 1);
        assert_eq!(links.outgoing[0].resolved, Some(id(2)));
    }

    #[test]
    fn an_unreadable_or_oversized_note_makes_backlinks_incomplete() {
        let mut unreadable = note(2, "Broken", "");
        unreadable.text = crate::ports::NoteText::Unavailable("source is pruned".to_owned());
        let huge = note(3, "Huge", &"x".repeat(INDEX_SOURCE_LIMIT + 1));
        let index = index(vec![note(1, "Alpha", ""), unreadable, huge]);
        let alpha = index.links(id(1)).expect("alpha");
        assert!(!alpha.exhaustive);
        assert_eq!(alpha.scanned, 0);
        assert_eq!(
            alpha.skipped,
            vec![
                "Broken: source is pruned".to_owned(),
                "Huge: exceeds the index byte bound".to_owned()
            ]
        );
        let broken = index.links(id(2)).expect("broken");
        assert_eq!(
            broken.outgoing_unavailable.as_deref(),
            Some("source is pruned")
        );
    }

    #[test]
    fn ambiguous_targets_produce_no_backlink() {
        let index = index(vec![
            note(1, "Twin", ""),
            note(2, "twin", ""),
            note(3, "Source", "[[Twin]]"),
        ]);
        assert!(index.links(id(1)).expect("first").backlinks.is_empty());
        assert_eq!(
            index.links(id(3)).expect("source").outgoing[0].problem,
            Some(crate::linking::LinkProblem::Ambiguous)
        );
    }

    fn markdown(byte: u8, title: &str, text: &str) -> crate::ports::CatalogNote {
        crate::ports::CatalogNote {
            path: Some(format!("{}.md", crate::linking::slug(title))),
            ..note(byte, title, text)
        }
    }

    fn found(index: &NoteIndex, from: u8) -> Vec<(String, crate::linking::blocks::Found)> {
        index
            .links(id(from))
            .expect("indexed")
            .blocks
            .into_iter()
            .map(|checked| (checked.reference.text, checked.found))
            .collect()
    }

    #[test]
    fn block_references_resolve_per_revision_and_report_what_is_missing() {
        let garden = "Beans need sun. ^beans\n\n- Beds ^beds\n  - Tomatoes\n";
        let journal = "See [[Garden#^beans]] and ![[Garden#^beds]].\n[[Garden#^gone]] [[Nowhere#^x]] [[#^here]]\n((only-1)) ((twice))\n\nMine. ^here\n";
        let other = "Elsewhere. ^only-1\n\nAgain. ^twice\n";
        let third = "Third. ^TWICE\n";
        let index = |garden: &str| {
            super::tests::index(vec![
                markdown(1, "Garden", garden),
                markdown(2, "Journal", journal),
                markdown(3, "Other", other),
                markdown(4, "Third", third),
            ])
        };
        let block =
            |document: u8, lines: std::ops::Range<usize>| crate::linking::blocks::Found::Block {
                document: id(document),
                lines,
            };
        let first = index(garden);
        assert_eq!(
            found(&first, 2),
            vec![
                ("Garden#^beans".to_owned(), block(1, 0..1)),
                ("Garden#^beds".to_owned(), block(1, 2..4)),
                (
                    "Garden#^gone".to_owned(),
                    crate::linking::blocks::Found::Missing
                ),
                (
                    "Nowhere#^x".to_owned(),
                    crate::linking::blocks::Found::Note(crate::linking::LinkProblem::Unresolved)
                ),
                ("#^here".to_owned(), block(2, 4..5)),
                ("((only-1))".to_owned(), block(3, 0..1)),
                (
                    "((twice))".to_owned(),
                    crate::linking::blocks::Found::Ambiguous
                ),
            ]
        );
        // The marker travels with its text: a later revision finds the moved block.
        let moved = index("# Garden\n\nIntro.\n\nBeans need sun. ^beans\n");
        assert_eq!(
            found(&moved, 2).first(),
            Some(&("Garden#^beans".to_owned(), block(1, 4..5)))
        );
        let missing = first
            .links(id(2))
            .expect("journal")
            .blocks
            .iter()
            .filter_map(|checked| checked.found.problem(&checked.reference))
            .collect::<Vec<_>>();
        assert_eq!(
            missing,
            vec![
                "no block ^gone in that note",
                "no note is named \"Nowhere\"",
                "more than one note holds ^twice",
            ]
        );
    }
}

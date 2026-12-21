//! An index updated from catalog deltas equals a full build of the later
//! catalog after every commit of seeded random note histories: create, edit
//! links, tags, aliases, tasks, blocks and media embeds, change recognized
//! text, rename into conflicting titles, archive, restore, delete, toggle
//! drafts, lose a source, and forget, where a moved erasure generation must
//! refuse the delta.

use mneme_notes::ports::{
    Catalog, CatalogDelta, CatalogKey, CatalogNote, NoteText, RecognizedText,
};
use mneme_notes::vault::NoteIndex;
use mneme_notes::vault::delta::DeltaRefusal;

type Outcome = Result<(), Box<dyn std::error::Error>>;

/// A small deterministic generator (SplitMix64), so every failure replays from
/// its seed.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next().checked_rem(bound.max(1)).unwrap_or(0)
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    fn pick<'a>(&mut self, choices: &[&'a str]) -> &'a str {
        let count = choices.len() as u64;
        // The remainder is below the slice length, so it fits a usize.
        let position = self.below(count) as usize;
        choices.get(position).copied().unwrap_or_default()
    }
}

/// Titles collide on purpose: a shared title or alias makes links ambiguous
/// until one of the notes is renamed or removed.
const TITLES: [&str; 6] = ["Garden", "Kitchen", "Herbs", "Plan", "Journal", "Garden"];
const ALIASES: [&str; 4] = ["Herb notes", "Garden", "Plot", "Kitchen garden"];
const TAGS: [&str; 4] = ["#soil", "#water", "#Soil", "#seeds"];
const FOLDERS: [&str; 4] = ["", "notes/", "templates/", "deep/er/"];
/// Captures notes embed; each has one recognized text the adapter selects.
const CAPTURES: u64 = 3;

fn scope() -> Result<mneme_core::ScopeId, Box<dyn std::error::Error>> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::User,
        "default",
    )?)
}

fn key(revision: u64, generation: u64) -> Result<CatalogKey, Box<dyn std::error::Error>> {
    let mut bytes = [0_u8; 16];
    bytes[..8].copy_from_slice(&revision.to_le_bytes());
    Ok(CatalogKey {
        revision: mneme_core::WorkspaceRevisionId::from_bytes(bytes),
        generation,
        scope: scope()?,
    })
}

fn document(number: u64) -> mneme_core::RecordId {
    let mut bytes = [0xA5_u8; 16];
    bytes[8..].copy_from_slice(&number.to_be_bytes());
    mneme_core::RecordId::from_bytes(bytes)
}

fn pin(tag: u8, number: u64) -> mneme_core::SourcePin {
    let mut record = [tag; 16];
    record[8..].copy_from_slice(&number.to_be_bytes());
    mneme_core::SourcePin::new(
        mneme_core::RecordId::from_bytes(record),
        mneme_core::RevisionId::from_bytes([tag; 16]),
    )
}

/// The capture `number` as a note embeds it.
fn capture(number: u64) -> mneme_core::SourcePin {
    pin(0xC0, number)
}

/// The recognized text selected for capture `number`.
fn recognized_text(number: u64) -> mneme_core::SourcePin {
    pin(0xD0, number)
}

fn embed(number: u64) -> String {
    let capture = capture(number);
    format!(
        "![clip](mneme-audio:{}/{})\n",
        capture.source().to_hex(),
        capture.revision().to_hex()
    )
}

fn path(random: &mut Seeded, title: &str, number: u64) -> String {
    let extension = if random.chance(50) { "md" } else { "adoc" };
    let folder = random.pick(&FOLDERS);
    let stem = if random.chance(30) {
        format!("note-{number}")
    } else {
        mneme_notes::linking::slug(title)
    };
    format!("{folder}{stem}.{extension}")
}

/// A source with whatever the index derives: links, tags, aliases, tasks,
/// block ids and references, media embeds, mentions and the occasional merge
/// conflict.
fn source(random: &mut Seeded, title: &str, path: &str) -> String {
    let markdown = mneme_notes::Format::of_path(path) == mneme_notes::Format::Markdown;
    let mut text = String::new();
    if random.chance(40) {
        let alias = random.pick(&ALIASES);
        if markdown {
            text.push_str(&format!("---\naliases: [{alias}]\nstatus: draft\n---\n"));
        } else {
            text.push_str(&format!("= {title}\n:aliases: {alias}\n:status: draft\n\n"));
        }
    } else if markdown {
        text.push_str(&format!("# {title}\n\n"));
    } else {
        text.push_str(&format!("= {title}\n\n"));
    }
    for line in 0..random.below(6) {
        match random.below(10) {
            0 => text.push_str(&format!("See [[{}]].\n", random.pick(&TITLES))),
            1 => text.push_str(&format!("Also [[{}]] here.\n", random.pick(&ALIASES))),
            2 => text.push_str(&format!("Tagged {} today.\n", random.pick(&TAGS))),
            3 => text.push_str(&format!("- [ ] water the {}\n", random.pick(&TITLES))),
            4 => text.push_str(&format!("A marked line ^blk{}\n", random.below(3))),
            5 => text.push_str(&format!(
                "Quoted (( blk{} )) and ((blk{}))\n",
                line,
                random.below(3)
            )),
            6 => text.push_str(&format!(
                "Deep [[{}#^blk{}]]\n",
                random.pick(&TITLES),
                random.below(3)
            )),
            7 => text.push_str(&format!(
                "The {} mentioned plainly.\n",
                random.pick(&TITLES).to_lowercase()
            )),
            8 => text.push_str(&embed(random.below(CAPTURES))),
            _ => text.push_str("<<<<<<< ours\nmine\n=======\ntheirs\n>>>>>>> theirs\n"),
        }
    }
    text
}

fn text(random: &mut Seeded, title: &str, path: &str) -> NoteText {
    if random.chance(5) {
        NoteText::Unavailable("source unavailable".to_owned())
    } else {
        NoteText::Text(source(random, title, path))
    }
}

/// The recognized text the adapter reads for the captures `text` embeds, at
/// the capture's current reading.
fn recognized(text: &NoteText, readings: &[u64; 3]) -> Vec<RecognizedText> {
    let NoteText::Text(source) = text else {
        return Vec::new();
    };
    mneme_notes::linking::media::references(source)
        .into_iter()
        .filter_map(|reference| {
            (0..CAPTURES).find(|number| capture(*number).source() == reference.source)
        })
        .map(|number| RecognizedText {
            media: capture(number),
            text: recognized_text(number),
            content: NoteText::Text(format!(
                "spoken words {number} take {}",
                readings.get(number as usize).copied().unwrap_or_default()
            )),
            is_corrected: false,
            is_alignment_invalidated: false,
            segments: Vec::new(),
        })
        .collect()
}

/// The notes of one scope, as the adapter reads them at one revision.
struct History {
    random: Seeded,
    notes: std::collections::BTreeMap<mneme_core::RecordId, CatalogNote>,
    /// The current reading of each capture's recognized text.
    readings: [u64; 3],
    created: u64,
    revision: u64,
    generation: u64,
}

/// What one commit did to the catalog.
enum Step {
    Committed,
    Forgot,
}

impl History {
    fn new(seed: u64) -> History {
        History {
            random: Seeded(seed),
            notes: std::collections::BTreeMap::new(),
            readings: [0; 3],
            created: 0,
            revision: 0,
            generation: 1,
        }
    }

    fn key(&self) -> Result<CatalogKey, Box<dyn std::error::Error>> {
        key(self.revision, self.generation)
    }

    fn catalog(&self) -> Result<Catalog, Box<dyn std::error::Error>> {
        Ok(Catalog {
            key: self.key()?,
            notes: self.notes.values().cloned().collect(),
        })
    }

    fn existing(&mut self) -> Option<mneme_core::RecordId> {
        let count = self.notes.len() as u64;
        if count == 0 {
            return None;
        }
        let position = self.random.below(count) as usize;
        self.notes.keys().nth(position).copied()
    }

    fn created(&mut self) -> CatalogNote {
        self.created = self.created.saturating_add(1);
        let number = self.created;
        let random = &mut self.random;
        let title = random.pick(&TITLES).to_owned();
        let path = path(random, &title, number);
        let text = text(random, &title, &path);
        CatalogNote {
            document: document(number),
            recognized: recognized(&text, &self.readings),
            text,
            has_draft: random.chance(10),
            title,
            path: if random.chance(5) { None } else { Some(path) },
        }
    }

    /// A capture is recognized again: every note embedding it reads the new
    /// text.
    fn recognize_again(&mut self) {
        let number = self.random.below(CAPTURES);
        if let Some(reading) = self.readings.get_mut(number as usize) {
            *reading = reading.saturating_add(1);
        }
        let readings = self.readings;
        for note in self.notes.values_mut() {
            note.recognized = recognized(&note.text, &readings);
        }
    }

    /// Apply one random operation; forgetting moves the erasure generation.
    fn operate(&mut self) -> Step {
        let Some(target) = self.existing().filter(|_| self.random.chance(85)) else {
            let note = self.created();
            self.notes.insert(note.document, note);
            return Step::Committed;
        };
        let operation = self.random.below(10);
        if operation == 0 {
            self.notes.remove(&target);
            self.generation = self.generation.saturating_add(1);
            return Step::Forgot;
        }
        if operation == 1 {
            self.notes.remove(&target);
            return Step::Committed;
        }
        if operation == 9 {
            self.recognize_again();
            return Step::Committed;
        }
        let readings = self.readings;
        let random = &mut self.random;
        let Some(note) = self.notes.get_mut(&target) else {
            return Step::Committed;
        };
        match operation {
            2 | 3 => {
                let path = note.path.clone().unwrap_or_default();
                note.text = text(random, &note.title, &path);
            }
            4 => {
                note.title = random.pick(&TITLES).to_owned();
                let number = random.below(1_000);
                note.path = Some(path(random, &note.title, number));
            }
            5 => {
                if let Some(path) = note.path.as_mut() {
                    if let Some(restored) = path.strip_prefix(mneme_notes::linking::ARCHIVE_PREFIX)
                    {
                        *path = restored.to_owned();
                    } else {
                        *path = format!("{}{path}", mneme_notes::linking::ARCHIVE_PREFIX);
                    }
                }
            }
            6 => note.has_draft = !note.has_draft,
            7 => note.text = NoteText::Unavailable("source was pruned".to_owned()),
            _ => {
                let path = note.path.clone().unwrap_or_default();
                note.text = text(random, &note.title, &path);
                note.has_draft = !note.has_draft;
            }
        }
        note.recognized = recognized(&note.text, &readings);
        Step::Committed
    }
}

/// The delta from `before` to the history's current catalog, as an adapter
/// derives it from the changed records. Some unchanged notes are re-read on
/// purpose, as a commit touching a note without changing it would.
fn delta(
    from: CatalogKey,
    before: &std::collections::BTreeMap<mneme_core::RecordId, CatalogNote>,
    history: &mut History,
) -> Result<CatalogDelta, Box<dyn std::error::Error>> {
    let mut upserted = Vec::new();
    let mut drafts = Vec::new();
    for (document, note) in &history.notes {
        match before.get(document) {
            None => upserted.push(note.clone()),
            Some(old) if old == note => {
                if history.random.chance(3) {
                    upserted.push(note.clone());
                }
            }
            Some(old) => {
                let mut flagged = old.clone();
                flagged.has_draft = note.has_draft;
                if flagged == *note {
                    drafts.push((*document, note.has_draft));
                } else {
                    upserted.push(note.clone());
                }
            }
        }
    }
    let removed = before
        .keys()
        .filter(|document| !history.notes.contains_key(*document))
        .copied()
        .collect();
    Ok(CatalogDelta {
        from,
        key: history.key()?,
        upserted,
        removed,
        drafts,
    })
}

/// Every public answer the vault reads from an index, compared one by one so
/// a failure names the query that diverged.
fn assert_same_answers(updated: &NoteIndex, rebuilt: &NoteIndex, context: &str) -> Outcome {
    let documents: Vec<mneme_core::RecordId> = rebuilt.notes().map(|note| note.document).collect();
    assert_eq!(
        updated.notes().collect::<Vec<_>>(),
        rebuilt.notes().collect::<Vec<_>>(),
        "{context}: listing"
    );
    assert_eq!(updated.tags(), rebuilt.tags(), "{context}: tags");
    assert_eq!(
        updated.link_pairs(),
        rebuilt.link_pairs(),
        "{context}: link pairs"
    );
    assert_eq!(
        updated.unmerged(),
        rebuilt.unmerged(),
        "{context}: unmerged"
    );
    assert_eq!(updated.drafted(), rebuilt.drafted(), "{context}: drafts");
    assert_eq!(
        updated.media_dependents(),
        rebuilt.media_dependents(),
        "{context}: media dependents"
    );
    for number in 0..CAPTURES {
        for record in [capture(number).source(), recognized_text(number).source()] {
            assert_eq!(
                updated.media_dependents_of(record),
                rebuilt.media_dependents_of(record),
                "{context}: dependents of {record}"
            );
        }
    }
    for target in TITLES.iter().chain(ALIASES.iter()) {
        assert_eq!(
            updated.resolve(target),
            rebuilt.resolve(target),
            "{context}: resolve {target}"
        );
    }
    for document in documents {
        assert_eq!(
            updated.links(document),
            rebuilt.links(document),
            "{context}: links"
        );
        assert_eq!(
            updated.unlinked_occurrences(document),
            rebuilt.unlinked_occurrences(document),
            "{context}: mentions"
        );
        assert_eq!(
            updated.aliases(document),
            rebuilt.aliases(document),
            "{context}: aliases"
        );
    }
    for query in ["garden", "water", "blk1", "spoken"] {
        assert_eq!(
            mneme_notes::search::run(updated, query, 25),
            mneme_notes::search::run(rebuilt, query, 25),
            "{context}: search {query}"
        );
    }
    assert_eq!(updated, rebuilt, "{context}: whole index");
    Ok(())
}

#[test]
fn deltas_over_random_histories_equal_a_full_rebuild_after_every_commit() -> Outcome {
    let mut forgets = 0_u32;
    let mut applied = 0_u32;
    for seed in 0..300_u64 {
        let mut history = History::new(seed);
        let mut index = NoteIndex::build(history.catalog()?);
        for step in 0..24_u32 {
            let before = history.notes.clone();
            let mut forgot = false;
            for _ in 0..=history.random.below(3) {
                forgot |= matches!(history.operate(), Step::Forgot);
            }
            history.revision = history.revision.saturating_add(1);
            let delta = delta(index.key().clone(), &before, &mut history)?;
            let rebuilt = NoteIndex::build(history.catalog()?);
            let context = format!("seed {seed} step {step}");
            match index.apply_delta(delta) {
                Ok(updated) => {
                    assert!(!forgot, "{context}: a delta crossed an erasure barrier");
                    assert_same_answers(&updated, &rebuilt, &context)?;
                    applied = applied.saturating_add(1);
                    index = updated;
                }
                Err(refusal) => {
                    assert!(forgot, "{context}: refused {refusal}");
                    assert!(matches!(refusal, DeltaRefusal::Barrier { .. }), "{context}");
                    forgets = forgets.saturating_add(1);
                    index = rebuilt;
                }
            }
        }
    }
    assert!(applied > 5_000, "{applied} deltas applied");
    assert!(forgets > 100, "{forgets} erasure barriers crossed");
    Ok(())
}

#[test]
fn a_delta_never_serves_a_forgotten_note_another_scope_or_another_base() -> Outcome {
    let mut history = History::new(7);
    for _ in 0..6 {
        history.operate();
    }
    let index = NoteIndex::build(history.catalog()?);
    let Some(forgotten) = history.notes.keys().next().copied() else {
        return Err("the history holds no note".into());
    };
    let mut moved = history.key()?;
    moved.generation = moved.generation.saturating_add(1);
    let indexed = index.key().generation;
    let barrier = CatalogDelta {
        from: index.key().clone(),
        key: moved,
        upserted: Vec::new(),
        removed: vec![forgotten],
        drafts: Vec::new(),
    };
    assert_eq!(
        index.apply_delta(barrier),
        Err(DeltaRefusal::Barrier {
            indexed,
            delta: indexed.saturating_add(1),
        })
    );
    let mut elsewhere = history.key()?;
    elsewhere.scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "other")?;
    let other = CatalogDelta {
        from: index.key().clone(),
        key: elsewhere,
        upserted: Vec::new(),
        removed: Vec::new(),
        drafts: Vec::new(),
    };
    assert_eq!(index.apply_delta(other), Err(DeltaRefusal::Scope));
    // A delta derived from another revision would relabel this index as the
    // later one without the changes in between.
    let stale = key(41, indexed)?;
    let wrong_base = CatalogDelta {
        from: stale.clone(),
        key: key(42, indexed)?,
        upserted: Vec::new(),
        removed: vec![forgotten],
        drafts: Vec::new(),
    };
    assert_eq!(
        index.apply_delta(wrong_base),
        Err(DeltaRefusal::Base {
            indexed: index.key().revision,
            delta: stale.revision,
        })
    );
    let Some(note) = history.notes.get(&forgotten).cloned() else {
        return Err("the note vanished".into());
    };
    let repeated = CatalogDelta {
        from: index.key().clone(),
        key: history.key()?,
        upserted: vec![note],
        removed: vec![forgotten],
        drafts: Vec::new(),
    };
    assert_eq!(
        index.apply_delta(repeated),
        Err(DeltaRefusal::Repeated(forgotten))
    );
    Ok(())
}

fn numbered(number: u64) -> CatalogNote {
    CatalogNote {
        document: document(number),
        title: format!("n{number:06}"),
        path: Some(format!("n{number:06}.adoc")),
        text: NoteText::Text("x".to_owned()),
        has_draft: false,
        recognized: Vec::new(),
    }
}

/// An AsciiDoc note naming `ids` as block ids, one paragraph each.
fn marked(number: u64, ids: impl Iterator<Item = String>) -> CatalogNote {
    let mut text = format!("= n{number:06}\n\n");
    for id in ids {
        text.push_str(&format!("[#{id}]\nA block.\n\n"));
    }
    CatalogNote {
        text: NoteText::Text(text),
        ..numbered(number)
    }
}

#[test]
fn editing_one_marker_of_a_note_at_the_marker_limit_matches_a_rebuild() -> Outcome {
    let limit = mneme_notes::linking::blocks::MARKER_LIMIT;
    let ids = |renamed: Option<usize>| {
        (0..limit).map(move |position| match renamed {
            Some(changed) if changed == position => "renamed-block".to_owned(),
            _ => format!("b{position}"),
        })
    };
    // Another note shares some ids, so their owner lists hold two notes.
    let sharing = marked(2, (0..8).map(|position| format!("b{position}")));
    let index = NoteIndex::build(Catalog {
        key: key(1, 1)?,
        notes: vec![marked(1, ids(None)), sharing.clone()],
    });
    assert_eq!(
        index
            .markers(document(1))
            .map(|markers| markers.found.len()),
        Some(limit)
    );
    let edited = marked(1, ids(Some(3)));
    let updated = index
        .apply_delta(CatalogDelta {
            from: key(1, 1)?,
            key: key(2, 1)?,
            upserted: vec![edited.clone()],
            removed: Vec::new(),
            drafts: Vec::new(),
        })
        .map_err(|refusal| refusal.to_string())?;
    let rebuilt = NoteIndex::build(Catalog {
        key: key(2, 1)?,
        notes: vec![edited, sharing],
    });
    assert_eq!(updated, rebuilt);
    Ok(())
}

#[test]
fn the_note_bound_holds_across_deltas_and_a_truncated_index_is_rebuilt() -> Outcome {
    let limit = mneme_notes::vault::INDEX_NOTE_LIMIT as u64;
    let full: Vec<CatalogNote> = (1..=limit).map(numbered).collect();
    let index = NoteIndex::build(Catalog {
        key: key(1, 1)?,
        notes: full.clone(),
    });
    assert!(!index.is_truncated());
    // A note that sorts first pushes the last one beyond the bound.
    let first = CatalogNote {
        title: "a first".to_owned(),
        path: Some("a-first.adoc".to_owned()),
        ..numbered(0)
    };
    let mut grown = full.clone();
    grown.push(first.clone());
    let rebuilt = NoteIndex::build(Catalog {
        key: key(2, 1)?,
        notes: grown,
    });
    let updated = index
        .apply_delta(CatalogDelta {
            from: key(1, 1)?,
            key: key(2, 1)?,
            upserted: vec![first],
            removed: Vec::new(),
            drafts: Vec::new(),
        })
        .map_err(|refusal| refusal.to_string())?;
    assert!(updated.is_truncated());
    assert_eq!(updated.total(), rebuilt.total());
    assert!(
        updated == rebuilt,
        "the bounded index differs from a rebuild"
    );
    assert_eq!(
        updated.apply_delta(CatalogDelta {
            from: key(2, 1)?,
            key: key(3, 1)?,
            upserted: Vec::new(),
            removed: vec![document(0)],
            drafts: Vec::new(),
        }),
        Err(DeltaRefusal::Truncated)
    );
    // 100,001 -> 100,000: the omitted note leaves. The index never held it,
    // so only a rebuild can say the scope is complete again.
    let Some(omitted) = full.last().map(|note| note.document) else {
        return Err("no notes were built".into());
    };
    assert!(updated.note(omitted).is_none());
    assert_eq!(
        updated.apply_delta(CatalogDelta {
            from: key(2, 1)?,
            key: key(3, 1)?,
            upserted: Vec::new(),
            removed: vec![omitted],
            drafts: Vec::new(),
        }),
        Err(DeltaRefusal::Truncated)
    );
    Ok(())
}

#[test]
fn a_bounded_index_omits_beyond_its_bound_and_refuses_membership_deltas() -> Outcome {
    let notes: Vec<CatalogNote> = (1..=3).map(numbered).collect();
    let index = NoteIndex::build_with_limit(
        Catalog {
            key: key(1, 1)?,
            notes: notes.clone(),
        },
        2,
    );
    assert!(index.is_truncated());
    assert_eq!(index.total(), 3);
    assert!(index.note(document(3)).is_none());
    assert_eq!(
        index.apply_delta(CatalogDelta {
            from: key(1, 1)?,
            key: key(2, 1)?,
            upserted: Vec::new(),
            removed: vec![document(3)],
            drafts: Vec::new(),
        }),
        Err(DeltaRefusal::Truncated)
    );
    // A delta that only moves draft flags keeps the bound and the total.
    let drafted = index
        .apply_delta(CatalogDelta {
            from: key(1, 1)?,
            key: key(2, 1)?,
            upserted: Vec::new(),
            removed: Vec::new(),
            drafts: vec![(document(1), true)],
        })
        .map_err(|refusal| refusal.to_string())?;
    assert_eq!(drafted.total(), 3);
    assert!(drafted.drafted().contains(&document(1)));
    Ok(())
}

#[test]
fn media_dependents_name_only_the_notes_reading_a_record() -> Outcome {
    let readings = [0; 3];
    let with_media = |number: u64, embeds: &[u64]| {
        let source: String = embeds.iter().map(|capture| embed(*capture)).collect();
        let text = NoteText::Text(format!("= Note {number}\n\n{source}"));
        CatalogNote {
            document: document(number),
            title: format!("Note {number}"),
            path: Some(format!("note-{number}.adoc")),
            recognized: recognized(&text, &readings),
            text,
            has_draft: false,
        }
    };
    let oversized = CatalogNote {
        text: NoteText::Text("y".repeat(mneme_notes::vault::INDEX_SOURCE_LIMIT + 1)),
        ..numbered(9)
    };
    let index = NoteIndex::build(Catalog {
        key: key(1, 1)?,
        notes: vec![
            with_media(1, &[0]),
            with_media(2, &[0, 1]),
            with_media(3, &[]),
            numbered(4),
            oversized,
        ],
    });
    let set = |documents: &[u64]| -> std::collections::BTreeSet<mneme_core::RecordId> {
        documents.iter().map(|number| document(*number)).collect()
    };
    // The oversized note's references are unknown, so every media record may
    // change it; notes without media never depend on one.
    assert_eq!(
        index.media_dependents_of(capture(0).source()),
        set(&[1, 2, 9])
    );
    assert_eq!(
        index.media_dependents_of(recognized_text(1).source()),
        set(&[2, 9])
    );
    assert_eq!(index.media_dependents_of(capture(2).source()), set(&[9]));
    assert_eq!(index.media_dependents(), set(&[1, 2, 9]));
    Ok(())
}

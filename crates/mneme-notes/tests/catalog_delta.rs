//! An index updated from catalog deltas equals a full build of the later
//! catalog after every commit of seeded random note histories: create, edit
//! links, tags, aliases, tasks and blocks, rename into conflicting titles,
//! archive, restore, delete, toggle drafts, lose a source, and forget, where a
//! moved erasure generation must refuse the delta.
#![allow(clippy::expect_used)] // the test fails loudly on a malformed fixture

use mneme_notes::ports::{Catalog, CatalogDelta, CatalogKey, CatalogNote, NoteText};
use mneme_notes::vault::NoteIndex;
use mneme_notes::vault::delta::DeltaRefusal;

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
        self.next() % bound
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    fn pick<'a>(&mut self, choices: &[&'a str]) -> &'a str {
        let position = usize::try_from(self.below(choices.len() as u64)).expect("index");
        choices[position]
    }
}

/// Titles collide on purpose: a shared title or alias makes links ambiguous
/// until one of the notes is renamed or removed.
const TITLES: [&str; 6] = ["Garden", "Kitchen", "Herbs", "Plan", "Journal", "Garden"];
const ALIASES: [&str; 4] = ["Herb notes", "Garden", "Plot", "Kitchen garden"];
const TAGS: [&str; 4] = ["#soil", "#water", "#Soil", "#seeds"];
const FOLDERS: [&str; 4] = ["", "notes/", "templates/", "deep/er/"];

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "default").expect("scope")
}

fn key(revision: u64, generation: u64) -> CatalogKey {
    let mut bytes = [0_u8; 16];
    bytes[..8].copy_from_slice(&revision.to_le_bytes());
    CatalogKey {
        revision: mneme_core::WorkspaceRevisionId::from_bytes(bytes),
        generation,
        scope: scope(),
    }
}

fn document(number: u64) -> mneme_core::RecordId {
    let mut bytes = [0xA5_u8; 16];
    bytes[8..].copy_from_slice(&number.to_be_bytes());
    mneme_core::RecordId::from_bytes(bytes)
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
/// block ids and references, mentions and the occasional merge conflict.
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
        match random.below(9) {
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

fn created(random: &mut Seeded, number: u64) -> CatalogNote {
    let title = random.pick(&TITLES).to_owned();
    let path = path(random, &title, number);
    CatalogNote {
        document: document(number),
        text: text(random, &title, &path),
        has_draft: random.chance(10),
        title,
        path: if random.chance(5) { None } else { Some(path) },
        recognized: Vec::new(),
    }
}

/// The notes of one scope, as the adapter reads them at one revision.
struct History {
    random: Seeded,
    notes: std::collections::BTreeMap<mneme_core::RecordId, CatalogNote>,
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
            created: 0,
            revision: 0,
            generation: 1,
        }
    }

    fn key(&self) -> CatalogKey {
        key(self.revision, self.generation)
    }

    fn catalog(&self) -> Catalog {
        Catalog {
            key: self.key(),
            notes: self.notes.values().cloned().collect(),
        }
    }

    fn existing(&mut self) -> Option<mneme_core::RecordId> {
        let count = self.notes.len() as u64;
        if count == 0 {
            return None;
        }
        let position = usize::try_from(self.random.below(count)).expect("index");
        self.notes.keys().nth(position).copied()
    }

    /// Apply one random operation; forgetting moves the erasure generation.
    fn operate(&mut self) -> Step {
        let Some(target) = self.existing().filter(|_| self.random.chance(85)) else {
            self.created = self.created.saturating_add(1);
            let note = created(&mut self.random, self.created);
            self.notes.insert(note.document, note);
            return Step::Committed;
        };
        let random = &mut self.random;
        let operation = random.below(9);
        if operation == 0 {
            self.notes.remove(&target);
            self.generation = self.generation.saturating_add(1);
            return Step::Forgot;
        }
        if operation == 1 {
            self.notes.remove(&target);
            return Step::Committed;
        }
        let note = self.notes.get_mut(&target).expect("existing note");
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
        Step::Committed
    }
}

/// The delta from `before` to the history's current catalog, as an adapter
/// derives it from the changed records. Some unchanged notes are re-read on
/// purpose, as a commit touching a note without changing it would.
fn delta(
    before: &std::collections::BTreeMap<mneme_core::RecordId, CatalogNote>,
    history: &mut History,
) -> CatalogDelta {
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
    CatalogDelta {
        key: history.key(),
        upserted,
        removed,
        drafts,
    }
}

/// Every public answer the vault reads from an index, compared one by one so
/// a failure names the query that diverged.
fn assert_same_answers(updated: &NoteIndex, rebuilt: &NoteIndex, context: &str) {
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
    for query in ["garden", "water", "blk1"] {
        assert_eq!(
            mneme_notes::search::run(updated, query, 25),
            mneme_notes::search::run(rebuilt, query, 25),
            "{context}: search {query}"
        );
    }
    assert_eq!(updated, rebuilt, "{context}: whole index");
}

#[test]
fn deltas_over_random_histories_equal_a_full_rebuild_after_every_commit() {
    let mut forgets = 0_u32;
    let mut applied = 0_u32;
    for seed in 0..300_u64 {
        let mut history = History::new(seed);
        let mut index = NoteIndex::build(history.catalog());
        for step in 0..24_u32 {
            let before = history.notes.clone();
            let mut forgot = false;
            for _ in 0..=history.random.below(3) {
                forgot |= matches!(history.operate(), Step::Forgot);
            }
            history.revision = history.revision.saturating_add(1);
            let delta = delta(&before, &mut history);
            let rebuilt = NoteIndex::build(history.catalog());
            let context = format!("seed {seed} step {step}");
            match index.apply_delta(delta) {
                Ok(updated) => {
                    assert!(!forgot, "{context}: a delta crossed an erasure barrier");
                    assert_same_answers(&updated, &rebuilt, &context);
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
}

#[test]
fn a_delta_never_serves_a_forgotten_note_or_another_scope() {
    let mut history = History::new(7);
    for _ in 0..6 {
        history.operate();
    }
    let index = NoteIndex::build(history.catalog());
    let forgotten = *history.notes.keys().next().expect("a note");
    let mut moved = history.key();
    moved.generation = moved.generation.saturating_add(1);
    let barrier = CatalogDelta {
        key: moved,
        upserted: Vec::new(),
        removed: vec![forgotten],
        drafts: Vec::new(),
    };
    assert_eq!(
        index.clone().apply_delta(barrier),
        Err(DeltaRefusal::Barrier {
            indexed: 1,
            delta: 2
        })
    );
    let mut elsewhere = history.key();
    elsewhere.scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "other").expect("scope");
    let other = CatalogDelta {
        key: elsewhere,
        upserted: Vec::new(),
        removed: Vec::new(),
        drafts: Vec::new(),
    };
    assert_eq!(index.clone().apply_delta(other), Err(DeltaRefusal::Scope));
    let note = history.notes.get(&forgotten).expect("note").clone();
    let repeated = CatalogDelta {
        key: history.key(),
        upserted: vec![note],
        removed: vec![forgotten],
        drafts: Vec::new(),
    };
    assert_eq!(
        index.apply_delta(repeated),
        Err(DeltaRefusal::Repeated(forgotten))
    );
}

#[test]
fn the_note_bound_holds_across_deltas_and_a_truncated_index_is_rebuilt() {
    let limit = mneme_notes::vault::INDEX_NOTE_LIMIT as u64;
    let note = |number: u64| CatalogNote {
        document: document(number),
        title: format!("n{number:06}"),
        path: Some(format!("n{number:06}.adoc")),
        text: NoteText::Text("x".to_owned()),
        has_draft: false,
        recognized: Vec::new(),
    };
    let full: Vec<CatalogNote> = (1..=limit).map(note).collect();
    let index = NoteIndex::build(Catalog {
        key: key(1, 1),
        notes: full.clone(),
    });
    assert!(!index.is_truncated());
    // A note that sorts first pushes the last one beyond the bound.
    let first = CatalogNote {
        title: "a first".to_owned(),
        path: Some("a-first.adoc".to_owned()),
        ..note(0)
    };
    let mut grown = full;
    grown.push(first.clone());
    let rebuilt = NoteIndex::build(Catalog {
        key: key(2, 1),
        notes: grown,
    });
    let updated = index
        .apply_delta(CatalogDelta {
            key: key(2, 1),
            upserted: vec![first],
            removed: Vec::new(),
            drafts: Vec::new(),
        })
        .expect("delta");
    assert!(updated.is_truncated());
    assert_eq!(updated.total(), rebuilt.total());
    assert!(
        updated == rebuilt,
        "the bounded index differs from a rebuild"
    );
    assert_eq!(
        updated.apply_delta(CatalogDelta {
            key: key(3, 1),
            upserted: Vec::new(),
            removed: vec![document(0)],
            drafts: Vec::new(),
        }),
        Err(DeltaRefusal::Truncated)
    );
}

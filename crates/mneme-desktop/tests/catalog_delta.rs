//! The vault keeps the note index it served last and updates it from the
//! records later commits changed: an unchanged revision reuses it, note
//! commits read only the notes they touched, and a forget or a missing cache
//! reads every note again. After every step the served index equals a full
//! build of a fresh catalog read, including over seeded random histories of
//! a real workspace. A workspace whose restore is pending serves nothing,
//! not even the cached index.

use mneme_desktop::notes::IndexRefresh;

type Fallible<T> = Result<T, Box<dyn std::error::Error>>;
type Outcome = Fallible<()>;

fn scope() -> Fallible<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        "cedar",
    )?)
}

fn config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    )
}

fn workspace() -> Fallible<tempfile::TempDir> {
    let temp = tempfile::tempdir()?;
    mneme_store::Workspace::create(temp.path(), config())?;
    Ok(temp)
}

fn vault(root: &std::path::Path, scope: mneme_core::ScopeId) -> mneme_desktop::notes::Vault {
    mneme_desktop::notes::Vault::open(root, "ui-test", scope)
}

/// Refresh the vault's index and check it against a full build of a fresh
/// catalog read at the same revision.
fn refresh(
    vault: &mneme_desktop::notes::Vault,
) -> Fallible<(mneme_notes::vault::NoteIndex, IndexRefresh)> {
    let (index, refresh) = vault.refresh_index()?;
    let rebuilt = mneme_notes::vault::NoteIndex::build(vault.catalog()?);
    assert!(
        index == rebuilt,
        "{refresh:?} served an index that differs from a rebuild"
    );
    Ok((index, refresh))
}

fn save(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    source: &str,
) -> Outcome {
    let mut controller = vault.open_note(document)?;
    controller.set_draft(source)?;
    controller.save_draft()?;
    Ok(())
}

fn updated(reread: Vec<mneme_core::RecordId>) -> IndexRefresh {
    IndexRefresh::Updated {
        reread,
        dropped: Vec::new(),
    }
}

fn random_identity() -> Fallible<[u8; 16]> {
    Ok(mneme_store::payload::random_bytes()?)
}

/// Commit `records` in `scope` straight through the store, as a peer or an
/// importer would, without a working file.
fn commit(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    records: Vec<mneme_store::RecordDraft>,
) -> Outcome {
    let mut workspace = mneme_store::Workspace::open(root, config())?;
    let base = workspace.current_revision()?;
    workspace.commit(mneme_store::CommitCommand {
        base,
        actor: "ui-test".to_owned(),
        scope: scope.clone(),
        idempotency_key: hex(&random_identity()?),
        records,
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;
    Ok(())
}

fn hex(bytes: &[u8; 16]) -> String {
    mneme_core::RecordId::from_bytes(*bytes).to_hex()
}

/// A new document reading `from`'s source record at its current revision,
/// as a version-one document's local source reference does.
fn share_source(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    from: mneme_core::RecordId,
    number: u64,
) -> Fallible<mneme_core::RecordId> {
    let workspace = mneme_store::Workspace::open(root, config())?;
    let current = workspace
        .current_record(from)?
        .ok_or("the shared note is missing")?;
    drop(workspace);
    let view = mneme_doc::DocumentView::parse(current.clone())?;
    let mut payload = current.payload;
    payload.insert(
        "title",
        mneme_core::Value::string(format!("Shared {number}")),
    );
    payload.insert(
        "path",
        mneme_core::Value::string(format!("shared-{number}.adoc")),
    );
    payload.insert(
        "source-revision",
        mneme_core::Reference::Local {
            target: view.source.source,
            kind: mneme_core::RecordKind::SourceRevision,
        }
        .to_value(),
    );
    let document = mneme_core::RecordId::from_bytes(random_identity()?);
    commit(
        root,
        scope,
        vec![mneme_store::RecordDraft {
            schema_version: current.schema_version,
            kind: mneme_core::RecordKind::Document,
            record_id: document,
            revision_id: mneme_core::RevisionId::from_bytes(random_identity()?),
            predecessor: None,
            scope: scope.clone(),
            payload,
        }],
    )?;
    Ok(document)
}

/// Commit a new revision of `document` in `to`, as promoting a hypothesis
/// record into an operational scope does.
fn promote(
    root: &std::path::Path,
    document: mneme_core::RecordId,
    to: &mneme_core::ScopeId,
) -> Outcome {
    let workspace = mneme_store::Workspace::open(root, config())?;
    let current = workspace
        .current_record(document)?
        .ok_or("the promoted note is missing")?;
    drop(workspace);
    commit(
        root,
        to,
        vec![mneme_store::RecordDraft {
            schema_version: current.schema_version,
            kind: current.kind,
            record_id: document,
            revision_id: mneme_core::RevisionId::from_bytes(random_identity()?),
            predecessor: Some(current.revision_id),
            scope: to.clone(),
            payload: current.payload,
        }],
    )
}

/// A quarter second of 8 kHz mono 16-bit silence with one click, as WAV.
fn wav() -> Vec<u8> {
    let samples: Vec<i16> = (0..2_000_i16)
        .map(|sample| if sample == 1_000 { 4_000 } else { 0 })
        .collect();
    let data_bytes = u32::try_from(samples.len() * 2).unwrap_or(u32::MAX);
    let mut bytes = Vec::with_capacity(44 + samples.len() * 2);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&8_000_u32.to_le_bytes());
    bytes.extend_from_slice(&16_000_u32.to_le_bytes());
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_bytes.to_le_bytes());
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

fn import_audio(
    vault: &mneme_desktop::notes::Vault,
    title: &str,
) -> Fallible<mneme_desktop::model::media::intake::ImportedAudio> {
    Ok(vault.import_audio(
        &wav(),
        title,
        &mneme_desktop::model::media::intake::AudioOrigin::File {
            name: format!("{title}.wav"),
        },
    )?)
}

/// The embed a note writes to show `capture`.
fn embed(capture: mneme_core::SourcePin) -> String {
    let target =
        mneme_notes::linking::media::target(mneme_notes::linking::media::Medium::Audio, capture);
    format!("![clip]({target})\n")
}

#[test]
fn note_commits_update_the_cached_index_from_the_revision_delta() -> Outcome {
    let temp = workspace()?;
    let vault = vault(temp.path(), scope()?);
    let (empty, first) = refresh(&vault)?;
    assert!(matches!(first, IndexRefresh::Rebuilt(_)), "{first:?}");
    let (again, reused) = refresh(&vault)?;
    assert_eq!(reused, IndexRefresh::Cached);
    assert_eq!(again, empty);

    let alpha = vault.create_note("Alpha", mneme_notes::Format::AsciiDoc)?;
    assert_eq!(refresh(&vault)?.1, updated(vec![alpha]));

    let beta = vault.create_note("Beta", mneme_notes::Format::Markdown)?;
    assert_eq!(refresh(&vault)?.1, updated(vec![beta]));
    save(&vault, beta, "# Beta\n\nSee [[Gamma]] #seeds.\n")?;
    let (index, edited) = refresh(&vault)?;
    assert_eq!(edited, updated(vec![beta]));
    let gamma_link = |index: &mneme_notes::vault::NoteIndex| {
        index.links(beta).and_then(|links| {
            links
                .outgoing
                .iter()
                .find(|link| link.target == "Gamma")
                .and_then(|link| link.resolved)
        })
    };
    assert_eq!(gamma_link(&index), None);
    assert_eq!(index.note_tags(beta), ["seeds"]);

    // Renaming Alpha resolves Beta's dangling link without reading Beta again.
    vault.rename_note(
        alpha,
        mneme_desktop::notes::creation::RenameRequest {
            title: "Gamma",
            path: "gamma.adoc",
        },
    )?;
    let (index, renamed) = refresh(&vault)?;
    assert_eq!(renamed, updated(vec![alpha]));
    assert_eq!(gamma_link(&index), Some(alpha));
    let backlinks = index.links(alpha).ok_or("alpha links")?.backlinks;
    assert_eq!(
        backlinks
            .iter()
            .map(|note| note.document)
            .collect::<Vec<_>>(),
        vec![beta]
    );

    vault.archive_note(alpha)?;
    let (index, archived) = refresh(&vault)?;
    assert_eq!(archived, updated(vec![alpha]));
    assert_eq!(
        index.note(alpha).map(|note| note.path.as_str()),
        Some("archive/gamma.adoc")
    );
    vault.restore_note(alpha)?;
    assert_eq!(refresh(&vault)?.1, updated(vec![alpha]));

    // A note of another scope changes the revision but no note of this one.
    self::vault(
        temp.path(),
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch")?,
    )
    .create_note("Birch note", mneme_notes::Format::AsciiDoc)?;
    let (index, elsewhere) = refresh(&vault)?;
    assert_eq!(elsewhere, updated(Vec::new()));
    assert_eq!(index.total(), 2);

    // A draft lives outside the ledger: the revision is unchanged, so the
    // cached index is reused with the draft flag read again.
    let mut controller = vault.open_note(alpha)?;
    controller.set_draft("= Gamma\n\nunsaved words\n")?;
    let (index, drafted) = refresh(&vault)?;
    assert_eq!(drafted, IndexRefresh::Cached);
    assert!(index.note(alpha).is_some_and(|note| note.pending_draft));
    Ok(())
}

#[test]
fn forgetting_a_note_reads_every_note_again_and_never_serves_it() -> Outcome {
    let temp = workspace()?;
    let vault = vault(temp.path(), scope()?);
    let alpha = vault.create_note("Alpha", mneme_notes::Format::AsciiDoc)?;
    save(&vault, alpha, "= Alpha\n\nA forgettable aubergine.\n")?;
    let beta = vault.create_note("Beta", mneme_notes::Format::AsciiDoc)?;
    save(&vault, beta, "= Beta\n\nSee [[Alpha]].\n")?;
    let (index, _) = refresh(&vault)?;
    assert_eq!(index.links(alpha).ok_or("links")?.backlinks.len(), 1);

    vault.delete_note(alpha)?;
    let (index, forgot) = refresh(&vault)?;
    assert!(matches!(forgot, IndexRefresh::Rebuilt(_)), "{forgot:?}");
    assert!(index.note(alpha).is_none());
    assert!(index.source(alpha).is_none());
    let search = mneme_notes::search::run(&index, "aubergine", 10)
        .map_err(|refusal| format!("{refusal:?}"))?;
    assert!(
        search.hits.is_empty(),
        "a forgotten source is never searched"
    );
    assert_eq!(
        index
            .links(beta)
            .ok_or("beta links")?
            .outgoing
            .iter()
            .map(|link| link.resolved)
            .collect::<Vec<_>>(),
        vec![None]
    );
    assert_eq!(refresh(&vault)?.1, IndexRefresh::Cached);
    Ok(())
}

#[test]
fn a_vault_without_a_cached_index_reads_every_note_and_clones_share_one() -> Outcome {
    let temp = workspace()?;
    let vault = vault(temp.path(), scope()?);
    vault.create_note("Alpha", mneme_notes::Format::AsciiDoc)?;
    refresh(&vault)?;
    let clone = vault.clone();
    assert_eq!(refresh(&clone)?.1, IndexRefresh::Cached);
    let fresh = self::vault(temp.path(), scope()?);
    assert_eq!(
        refresh(&fresh)?.1,
        IndexRefresh::Rebuilt("no index was cached".to_owned())
    );
    Ok(())
}

#[test]
fn a_pending_restore_refuses_even_a_cached_index() -> Outcome {
    let temp = workspace()?;
    let vault = vault(temp.path(), scope()?);
    let alpha = vault.create_note("Alpha", mneme_notes::Format::AsciiDoc)?;
    save(&vault, alpha, "= Alpha\n\nrestored plaintext\n")?;
    refresh(&vault)?;
    assert_eq!(refresh(&vault)?.1, IndexRefresh::Cached);
    // The workspace is replaced by a restore whose suppression ledger is
    // not applied yet: the engine refuses every read until it is.
    mneme_store::Workspace::open_restored(temp.path(), config())?;
    for reader in [vault.clone(), vault.clone()] {
        let Err(error) = reader.refresh_index() else {
            return Err("a restore-pending workspace served the cached index".into());
        };
        assert!(
            error.to_string().contains("suppression ledger"),
            "the engine's denial is returned as it is: {error}"
        );
        assert!(reader.index().is_err());
    }
    Ok(())
}

#[test]
fn a_changed_note_never_hides_another_note_reading_its_source() -> Outcome {
    let temp = workspace()?;
    let cedar = scope()?;
    let vault = vault(temp.path(), cedar.clone());
    let alpha = vault.create_note("Alpha", mneme_notes::Format::AsciiDoc)?;
    save(&vault, alpha, "= Alpha\n\nfirst words\n")?;
    refresh(&vault)?;
    let shared = share_source(temp.path(), &cedar, alpha, 1)?;
    let (index, added) = refresh(&vault)?;
    assert_eq!(added, updated(vec![shared]));
    assert_eq!(index.source(shared), index.source(alpha));
    // One commit changes Alpha and the source record both notes read.
    save(&vault, alpha, "= Alpha\n\nsecond words\n")?;
    let (index, edited) = refresh(&vault)?;
    let IndexRefresh::Updated { reread, .. } = edited else {
        return Err(format!("the edit was not applied as a delta: {edited:?}").into());
    };
    assert!(reread.contains(&alpha));
    assert!(
        reread.contains(&shared),
        "the other note reading the changed source was skipped"
    );
    assert_eq!(index.source(shared), Some("= Alpha\n\nsecond words\n"));
    Ok(())
}

#[test]
fn a_change_rereads_only_the_media_notes_that_read_it() -> Outcome {
    let temp = workspace()?;
    let vault = vault(temp.path(), scope()?);
    let clip = import_audio(&vault, "Clip")?;
    let reader = vault.create_note("Reader", mneme_notes::Format::AsciiDoc)?;
    save(
        &vault,
        reader,
        &format!("= Reader\n\n{}", embed(clip.capture)),
    )?;
    let (index, _) = refresh(&vault)?;
    assert_eq!(
        index.media_dependents(),
        [clip.document, reader].into_iter().collect()
    );
    // An unrelated note and a note of another scope commit sources and
    // documents; neither reads the capture, so no media note is read again.
    let plain = vault.create_note("Plain", mneme_notes::Format::AsciiDoc)?;
    assert_eq!(refresh(&vault)?.1, updated(vec![plain]));
    save(&vault, plain, "= Plain\n\nno media here\n")?;
    assert_eq!(refresh(&vault)?.1, updated(vec![plain]));
    self::vault(
        temp.path(),
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch")?,
    )
    .create_note("Birch note", mneme_notes::Format::AsciiDoc)?;
    assert_eq!(refresh(&vault)?.1, updated(Vec::new()));
    // A second original is a captured source no note reads yet.
    let other = import_audio(&vault, "Other clip")?;
    assert_eq!(refresh(&vault)?.1, updated(vec![other.document]));
    Ok(())
}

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
        self.next() % bound.max(1)
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    fn choose<T: Copy>(&mut self, choices: &[T]) -> Option<T> {
        let position = self.below(choices.len() as u64) as usize;
        choices.get(position).copied()
    }
}

/// One operation of a random history.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Operation {
    Create,
    Edit,
    Rename,
    Archive,
    Forget,
    Share,
    Promote,
    Draft,
    Capture,
}

/// A seeded random history driven through a real workspace and vault.
struct History {
    random: Seeded,
    root: std::path::PathBuf,
    cedar: mneme_core::ScopeId,
    vault: mneme_desktop::notes::Vault,
    ideas: mneme_desktop::notes::Vault,
    /// Notes the vault created and still lists.
    notes: Vec<mneme_core::RecordId>,
    captures: Vec<mneme_core::SourcePin>,
    created: u64,
}

impl History {
    fn title(&mut self) -> String {
        let number = self.random.below(self.created.saturating_add(1));
        format!("Note {number}")
    }

    /// A source with links, tags, block ids and references, and embeds.
    fn source(&mut self, title: &str) -> String {
        let mut text = format!("= {title}\n\n");
        for _ in 0..self.random.below(5) {
            match self.random.below(6) {
                0 => text.push_str(&format!("See [[{}]].\n", self.title())),
                1 => text.push_str(&format!("Tagged #t{}.\n", self.random.below(3))),
                2 => text.push_str(&format!("A marked line ^blk{}\n", self.random.below(3))),
                3 => text.push_str(&format!("Quoted ((blk{}))\n", self.random.below(3))),
                4 => {
                    if let Some(capture) = self.random.choose(&self.captures) {
                        text.push_str(&embed(capture));
                    }
                }
                _ => text.push_str("plain words\n"),
            }
        }
        text
    }

    /// Apply one random operation; `false` when it committed nothing.
    fn operate(&mut self, operation: Operation) -> Fallible<bool> {
        let target = self.random.choose(&self.notes);
        let done = match (operation, target) {
            (Operation::Create, _) | (_, None) => {
                self.created = self.created.saturating_add(1);
                let title = format!("Note {}", self.created);
                let format = if self.random.chance(50) {
                    mneme_notes::Format::Markdown
                } else {
                    mneme_notes::Format::AsciiDoc
                };
                let note = self.vault.create_note(&title, format)?;
                self.notes.push(note);
                true
            }
            (Operation::Edit, Some(note)) => {
                let title = self
                    .vault
                    .index()?
                    .note(note)
                    .map(|note| note.title.clone());
                let source = self.source(&title.unwrap_or_default());
                save(&self.vault, note, &source).is_ok()
            }
            (Operation::Rename, Some(note)) => {
                self.created = self.created.saturating_add(1);
                let index = self.vault.index()?;
                let extension = index
                    .note(note)
                    .and_then(|summary| {
                        summary.path.rsplit_once('.').map(|(_, ext)| ext.to_owned())
                    })
                    .unwrap_or_else(|| "adoc".to_owned());
                let title = format!("Note {}", self.created);
                let path = format!("renamed-{}.{extension}", self.created);
                self.vault
                    .rename_note(
                        note,
                        mneme_desktop::notes::creation::RenameRequest {
                            title: &title,
                            path: &path,
                        },
                    )
                    .is_ok()
            }
            (Operation::Archive, Some(note)) => {
                let is_archived = self.vault.index()?.note(note).is_some_and(|summary| {
                    summary
                        .path
                        .starts_with(mneme_notes::linking::ARCHIVE_PREFIX)
                });
                if is_archived {
                    self.vault.restore_note(note).is_ok()
                } else {
                    self.vault.archive_note(note).is_ok()
                }
            }
            (Operation::Forget, Some(note)) => {
                self.notes.retain(|known| *known != note);
                self.vault.delete_note(note).is_ok()
            }
            (Operation::Share, Some(note)) => {
                self.created = self.created.saturating_add(1);
                share_source(&self.root, &self.cedar, note, self.created).is_ok()
            }
            (Operation::Promote, _) => {
                self.created = self.created.saturating_add(1);
                let idea = self.ideas.create_note(
                    &format!("Idea {}", self.created),
                    mneme_notes::Format::AsciiDoc,
                )?;
                promote(&self.root, idea, &self.cedar).is_ok()
            }
            (Operation::Draft, Some(note)) => {
                let mut controller = self.vault.open_note(note)?;
                controller.set_draft("= Drafted\n\nunsaved words\n").is_ok()
            }
            (Operation::Capture, _) => {
                self.created = self.created.saturating_add(1);
                let clip = import_audio(&self.vault, &format!("Clip {}", self.created))?;
                self.captures.push(clip.capture);
                self.notes.push(clip.document);
                true
            }
        };
        Ok(done)
    }
}

#[test]
fn random_histories_of_a_real_workspace_equal_a_full_rebuild_after_every_commit() -> Outcome {
    const OPERATIONS: [Operation; 12] = [
        Operation::Create,
        Operation::Edit,
        Operation::Edit,
        Operation::Edit,
        Operation::Rename,
        Operation::Archive,
        Operation::Forget,
        Operation::Share,
        Operation::Promote,
        Operation::Draft,
        Operation::Capture,
        Operation::Edit,
    ];
    let mut applied: std::collections::BTreeMap<Operation, u32> = std::collections::BTreeMap::new();
    let mut deltas = 0_u32;
    let mut unexpected = Vec::new();
    for seed in 0..4_u64 {
        let temp = workspace()?;
        let cedar = scope()?;
        let mut history = History {
            random: Seeded(seed),
            root: temp.path().to_path_buf(),
            vault: vault(temp.path(), cedar.clone()),
            ideas: vault(
                temp.path(),
                mneme_core::ScopeId::new(mneme_core::ScopeClass::Hypothesis, "ideas")?,
            ),
            cedar,
            notes: Vec::new(),
            captures: Vec::new(),
            created: 0,
        };
        refresh(&history.vault)?;
        for step in 0..36_u32 {
            let operation = history
                .random
                .choose(&OPERATIONS)
                .unwrap_or(Operation::Create);
            if !history.operate(operation)? {
                continue;
            }
            let count = applied.entry(operation).or_default();
            *count = count.saturating_add(1);
            let (_, refresh) = refresh(&history.vault)?;
            match refresh {
                IndexRefresh::Updated { .. } => deltas = deltas.saturating_add(1),
                IndexRefresh::Cached => {}
                IndexRefresh::Rebuilt(reason) => {
                    if operation != Operation::Forget {
                        unexpected.push(format!("seed {seed} step {step} {operation:?}: {reason}"));
                    }
                }
            }
        }
    }
    assert!(
        unexpected.is_empty(),
        "commits other than a forget read every note again: {unexpected:#?}"
    );
    for operation in OPERATIONS {
        assert!(
            applied.get(&operation).is_some_and(|count| *count > 0),
            "{operation:?} never ran: {applied:?}"
        );
    }
    assert!(deltas > 60, "{deltas} deltas applied");
    Ok(())
}

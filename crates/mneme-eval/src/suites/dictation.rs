//! Deterministic session/draft/publication contracts, separate from actual
//! streaming qualification. Endpoint events here are synthetic, not inference.

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

struct Session {
    vault: mneme_desktop::notes::Vault,
    controller: mneme_desktop::model::WorkspaceController,
    store: mneme_desktop::model::dictation::files::Store,
    journal: mneme_desktop::model::dictation::Journal,
    _temp: tempfile::TempDir,
}

impl Session {
    fn new(retention: mneme_desktop::model::dictation::Retention) -> Result<Self, String> {
        let (temp, _root, vault) = super::ui::fresh_vault()?;
        let document = vault
            .create_note("Synthetic dictation", mneme_notes::Format::Markdown)
            .map_err(err)?;
        let mut controller = vault.open_note(document).map_err(err)?;
        let (store, mut journal) = mneme_desktop::model::dictation::files::Store::create(
            &vault,
            &controller,
            retention,
            String::new(),
        )?;
        let source = format!(
            "{}{}{}",
            controller.draft_source(),
            journal.source_prefix()?,
            journal.anchor_line()
        );
        journal.expected_source_digest = mneme_desktop::model::dictation::source_digest(&source);
        journal.backend_identity = Some("deterministic endpoints; no speech model".to_owned());
        journal.lifecycle = mneme_desktop::model::dictation::Lifecycle::Listening;
        controller.set_draft(source).map_err(err)?;
        let mut result = Self {
            vault,
            controller,
            store,
            journal,
            _temp: temp,
        };
        result.store.save(&result.journal)?;
        Ok(result)
    }

    fn finalize(&mut self, sequence: u64, text: &str) -> Result<(), String> {
        self.journal.finalize(
            sequence,
            text.to_owned(),
            sequence * 16_000,
            (sequence + 1) * 16_000,
            1100,
        )?;
        self.store.save(&self.journal)
    }

    fn deliver(&mut self, sequence: u64, acknowledge: bool) -> Result<(), String> {
        let mut source = self.controller.draft_source().to_owned();
        if let Some(edit) = mneme_desktop::model::dictation::delivery(
            &self.journal,
            &source,
            sequence,
            self.journal.generation,
        )? {
            source.replace_range(edit.start..edit.end, &edit.replacement);
            self.controller.set_draft(&source).map_err(err)?;
        }
        if acknowledge {
            self.journal.expected_source_digest =
                mneme_desktop::model::dictation::source_digest(&source);
            self.journal.delivered.insert(sequence);
            self.store.save(&self.journal)?;
        }
        Ok(())
    }
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "revised-partials-and-ordered-exactly-once-finals" => ordered(),
        "manual-edits-and-target-changes-fence-delivery" => edited(),
        "stop-cancel-and-interruption-reject-late-hypotheses" => stopped(),
        "uncertain-delivery-and-flushed-temporaries-survive-restart" => restarted(),
        "retained-audio-publishes-original-clock-and-retries-idempotently" => retained(),
        "non-retained-originals-stay-unavailable" => non_retained(),
        "scope-and-forgetting-fence-and-clean-session-state" => forgotten(),
        other => Err(format!("unknown dictation acceptance case {other}")),
    }
}

pub fn execute(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/live-dictation", "live-dictation", run_case)
}

fn ordered() -> Result<(), String> {
    let mut session = Session::new(mneme_desktop::model::dictation::Retention::NonRetained)?;
    let before = session.controller.draft_source().to_owned();
    for text in ["Alice recorded sixty", "Alice recorded sixteen"] {
        session.journal.revise(0, text.to_owned(), 0, 16_000, 300)?;
    }
    if session.controller.draft_source() != before {
        return Err("partial entered the draft".to_owned());
    }
    session.finalize(0, "Alice recorded sixteen samples.")?;
    session.deliver(0, true)?;
    session.finalize(1, "The next number is 42.")?;
    session.deliver(1, true)?;
    let source = session.controller.draft_source().to_owned();
    session.journal.finalize(
        0,
        "Alice recorded sixteen samples.".to_owned(),
        0,
        48_000,
        9000,
    )?;
    session.deliver(0, true)?;
    if session.controller.draft_source() != source
        || source.matches("Alice recorded sixteen samples.").count() != 1
        || source.matches("The next number is 42.").count() != 1
        || source.find("Alice recorded") >= source.find("The next number")
        || session.controller.state().source.contains("Alice recorded")
    {
        return Err(
            "finals were duplicated, reordered or committed outside the draft path".to_owned(),
        );
    }
    Ok(())
}

fn edited() -> Result<(), String> {
    let mut session = Session::new(mneme_desktop::model::dictation::Retention::NonRetained)?;
    session.finalize(0, "sixty samples")?;
    session.deliver(0, true)?;
    session.finalize(1, "late words")?;
    let corrected = session
        .controller
        .draft_source()
        .replace("sixty", "sixteen");
    session.controller.set_draft(&corrected).map_err(err)?;
    if session.deliver(1, true).is_ok() || session.controller.draft_source() != corrected {
        return Err("late final overwrote a manual edit".to_owned());
    }
    if mneme_desktop::model::dictation::delivery(
        &session.journal,
        &corrected,
        1,
        session.journal.generation + 1,
    )
    .is_ok()
    {
        return Err("generation change did not fence delivery".to_owned());
    }
    Ok(())
}

fn stopped() -> Result<(), String> {
    for lifecycle in [
        mneme_desktop::model::dictation::Lifecycle::Complete,
        mneme_desktop::model::dictation::Lifecycle::Cancelled,
        mneme_desktop::model::dictation::Lifecycle::Interrupted,
        mneme_desktop::model::dictation::Lifecycle::TargetClosed,
    ] {
        let mut session = Session::new(mneme_desktop::model::dictation::Retention::NonRetained)?;
        let source = session.controller.draft_source().to_owned();
        session
            .journal
            .revise(0, "unstable".to_owned(), 0, 16_000, 500)?;
        session.journal.fence(lifecycle, "fixture interruption");
        if session
            .journal
            .finalize(0, "late".to_owned(), 0, 16_000, 1000)?
            || session
                .journal
                .revise(0, "late partial".to_owned(), 0, 16_000, 1000)?
            || session.journal.provisional.is_some()
            || session.controller.draft_source() != source
        {
            return Err("a stopped session accepted late output".to_owned());
        }
    }
    Ok(())
}

fn restarted() -> Result<(), String> {
    let mut session = Session::new(mneme_desktop::model::dictation::Retention::NonRetained)?;
    session.finalize(0, "durable words")?;
    session.deliver(0, false)?; // the draft committed; acknowledgement was lost
    let source = session
        .controller
        .draft_source()
        .replace("durable words", "human-corrected words");
    session.controller.set_draft(&source).map_err(err)?;
    let document = session.controller.state().document;
    let id = session.journal.session_id.clone();
    let current = session.store.journal_path();
    let version = current
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("journal version missing")?
        .parse::<u64>()
        .map_err(err)?;
    let temporary = current.with_file_name(format!("{:020}.tmp", version + 1));
    std::fs::write(&temporary, b"interrupted owned write").map_err(err)?;
    drop(session.store);
    drop(session.controller);
    let mut controller = session.vault.open_note(document).map_err(err)?;
    let (mut store, mut journal) =
        mneme_desktop::model::dictation::files::Store::reopen(&session.vault, document, &id)?;
    if journal.lifecycle != mneme_desktop::model::dictation::Lifecycle::Interrupted
        || !temporary.is_file()
    {
        return Err(
            "restart resumed a listening session or destroyed an interrupted temporary".to_owned(),
        );
    }
    if mneme_desktop::model::dictation::recovery_delivery(
        &journal,
        controller.draft_source(),
        0,
        journal.generation,
    )?
    .is_some()
        || controller.draft_source() != source
    {
        return Err("uncertain delivery duplicated or replaced corrected words".to_owned());
    }
    journal.delivered.insert(0);
    journal.expected_source_digest =
        mneme_desktop::model::dictation::source_digest(controller.draft_source());
    store.save(&journal)?;
    // An already acknowledged utterance cannot return after Undo removes its
    // receipt. The durable acknowledgement is independent of source syntax.
    controller
        .set_draft("a deliberately replaced draft")
        .map_err(err)?;
    if mneme_desktop::model::dictation::recovery_delivery(
        &journal,
        controller.draft_source(),
        0,
        journal.generation,
    )?
    .is_some()
    {
        return Err("acknowledged final was resurrected after a manual replacement".to_owned());
    }
    Ok(())
}

fn retained() -> Result<(), String> {
    let mut session = Session::new(mneme_desktop::model::dictation::Retention::Retained)?;
    let wav = super::voicenotes::wav(&[], 4)?; // synthetic original, not speech evidence
    std::fs::write(session.store.audio_path(), &wav).map_err(err)?;
    session.finalize(0, "first endpoint")?;
    session.deliver(0, true)?;
    session.finalize(1, "second endpoint")?;
    session.deliver(1, true)?;
    session.journal.fence(
        mneme_desktop::model::dictation::Lifecycle::Complete,
        "fixture endpoints finished",
    );
    mneme_desktop::model::dictation::publication::finish(
        &mut session.store,
        &mut session.journal,
        mneme_desktop::model::dictation::publication::Ending::Stopped,
        super::voicenotes::running_program,
    )?;
    let pin = mneme_desktop::model::dictation::publication::capture_pin(&session.journal)?;
    if session.vault.audio_bytes(pin).map_err(err)? != wav || session.store.audio_path().exists() {
        return Err("retention changed the original or left temporary capture bytes".to_owned());
    }
    let before = session.vault.capture_review(pin).map_err(err)?;
    let passages: Vec<_> = before.selected.iter().flat_map(|t| &t.segments).collect();
    if passages.len() != 2 {
        return Err("endpoint publication did not preserve both utterances".to_owned());
    }
    for (index, segment) in passages.iter().enumerate() {
        let interval = mneme_desktop::model::audio::Interval::of_location(
            pin,
            segment
                .location
                .as_ref()
                .ok_or("endpoint location missing")?,
        )
        .ok_or("no audio interval")?;
        if interval.start_seconds != index as f64 || interval.end_seconds != (index + 1) as f64 {
            return Err("a passage no longer names its original sample interval".to_owned());
        }
    }
    let selected: Vec<_> = before.selected.iter().map(|t| t.pin).collect();
    mneme_desktop::model::dictation::publication::finish(
        &mut session.store,
        &mut session.journal,
        mneme_desktop::model::dictation::publication::Ending::Stopped,
        super::voicenotes::running_program,
    )?;
    if session
        .vault
        .capture_review(pin)
        .map_err(err)?
        .selected
        .iter()
        .map(|t| t.pin)
        .collect::<Vec<_>>()
        != selected
    {
        return Err("retry duplicated durable endpoint publication".to_owned());
    }
    Ok(())
}

fn non_retained() -> Result<(), String> {
    let mut session = Session::new(mneme_desktop::model::dictation::Retention::NonRetained)?;
    std::fs::write(session.store.audio_path(), super::voicenotes::wav(&[], 1)?).map_err(err)?;
    session.finalize(0, "retained text without original")?;
    session.deliver(0, true)?;
    session.journal.fence(
        mneme_desktop::model::dictation::Lifecycle::Complete,
        "non-retained session stopped",
    );
    mneme_desktop::model::dictation::publication::finish(
        &mut session.store,
        &mut session.journal,
        mneme_desktop::model::dictation::publication::Ending::Stopped,
        || Err("non-retained dictation must not need a worker".to_owned()),
    )?;
    if session.journal.original_available
        || session.journal.capture.is_some()
        || session.store.audio_path().exists()
        || session.journal.original_unavailable_reason.is_none()
        || mneme_desktop::model::dictation::publication::answer(&session.journal).is_ok()
    {
        return Err("non-retained mode claimed or kept an original".to_owned());
    }
    Ok(())
}

fn forgotten() -> Result<(), String> {
    let mut session = Session::new(mneme_desktop::model::dictation::Retention::NonRetained)?;
    std::fs::write(session.store.audio_path(), super::voicenotes::wav(&[], 1)?).map_err(err)?;
    let document = session.controller.state().document;
    let other_scope = mneme_core::ScopeId::new(
        mneme_core::ScopeClass::parse("project").ok_or("scope class")?,
        "other",
    )
    .map_err(err)?;
    let other =
        mneme_desktop::notes::Vault::open(session.vault.root(), "dictation-eval", other_scope);
    if mneme_desktop::model::dictation::files::discover(&other, document).is_ok() {
        return Err("another scope discovered private dictation".to_owned());
    }
    let journal_path = session.store.journal_path();
    session.vault.delete_note(document).map_err(err)?;
    if session.store.save(&session.journal).is_ok()
        || session.store.check().is_ok()
        || session.store.audio_path().exists()
        || journal_path.exists()
    {
        return Err("forget did not fence and purge the owned session".to_owned());
    }
    session.journal.fence(
        mneme_desktop::model::dictation::Lifecycle::TargetClosed,
        "forgotten",
    );
    if session
        .journal
        .finalize(0, "late".to_owned(), 0, 16_000, 900)?
    {
        return Err("forgotten session accepted late text".to_owned());
    }
    Ok(())
}

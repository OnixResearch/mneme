//! The recognition records each capture's selected text is read through.

/// The recognition records that reach each capture's selected text, kept
/// apart from the notes reading sources, so a change to any candidate
/// output of a capture, selected or an alternative, schedules every note
/// embedding that capture, under the selection before the change and after.
///
/// - `runs`: each recognition run, with the text it outputs and the capture
///   it reads;
/// - `outputs`: each text any run outputs, with the runs naming it, so the
///   captures a text is a candidate of are known whether or not it is
///   selected;
/// - `segments`: each recognition segment, with the text it aligns;
/// - `through`: each source a segment's location is mapped through on its
///   way to the capture, with those captures;
/// - `lineage`: each source a candidate text's status is read through, its
///   exact `derived-from` lineage to the root with unresolved pins
///   included, with the texts reading it, since the engine reports a text
///   whose lineage does not resolve as erased. A run names the revision it
///   output, but the engine selects, and reads the status of, the current
///   revision of that text (a correction, say), whose lineage may reach
///   ancestors the output revision's does not; both lineages are indexed.
///
/// `through` and `lineage` are read from a recognized-text view. A segment
/// added without one, located on media other than its capture, leaves the
/// chains unknown (`chains_known` false) until the next such view. A run
/// added without one schedules the notes embedding its capture, which bring
/// that view, so its text's lineage is read before any note shows the text.
/// A lineage cut at its bound leaves the sources it reads unknown
/// (`is_lineage_cut`), so a changed source is then decided by a full read.
#[derive(Clone, Debug, Default)]
pub(super) struct MediaReaders {
    runs: std::collections::BTreeMap<
        mneme_core::RecordId,
        (mneme_core::RecordId, mneme_core::RecordId),
    >,
    outputs: std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeSet<mneme_core::RecordId>,
    >,
    segments: std::collections::BTreeMap<mneme_core::RecordId, mneme_core::RecordId>,
    through: std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeSet<mneme_core::RecordId>,
    >,
    lineage: std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeSet<mneme_core::RecordId>,
    >,
    pub(super) chains_known: bool,
    pub(super) is_lineage_cut: bool,
}

impl MediaReaders {
    /// Every run and segment `view` holds, with the location chains of the
    /// segments and the lineage of the texts when `view` is the view
    /// recognized text is read through: of each run's output revision and of
    /// the current revision of its text, the one the engine selects.
    pub(super) fn of_view(view: &mneme_memory::View, has_chains: bool) -> MediaReaders {
        let mut media = MediaReaders {
            chains_known: has_chains,
            ..MediaReaders::default()
        };
        let records = &view.snapshot().records;
        for record in records {
            if record.kind == mneme_core::RecordKind::RecognitionRun
                && let Ok(run) = mneme_memory::RecognitionRunView::parse(record.clone())
            {
                media.add_run(&run);
                if has_chains {
                    media.add_lineage(view, run.output);
                    if let Ok(current) = view.current_source_revision(run.output.source())
                        && current != run.output.revision()
                    {
                        media.add_lineage(
                            view,
                            mneme_core::SourcePin::new(run.output.source(), current),
                        );
                    }
                }
            }
        }
        for record in records {
            if record.kind != mneme_core::RecordKind::RecognitionSegment {
                continue;
            }
            let Ok(segment) = mneme_memory::RecognitionSegmentView::parse(record.clone()) else {
                continue;
            };
            media
                .segments
                .insert(segment.record.record_id, segment.text_source.source());
            if has_chains {
                let captures = media.captures_of_text(segment.text_source.source());
                for source in location_chain(view, segment.media_source) {
                    media
                        .through
                        .entry(source)
                        .or_default()
                        .extend(captures.iter().copied());
                }
            }
        }
        media
    }

    /// Index the lineage of recognized text `text` as
    /// [`mneme_memory::View::source_status_for`] follows it: the text and
    /// each `derived-from` ancestor by exact pin, up to the first pin the
    /// view cannot resolve, which is kept too since its record appearing
    /// may make the walk go on. A walk beyond the bound marks the lineage
    /// cut instead of indexing part of it as the whole.
    fn add_lineage(&mut self, view: &mneme_memory::View, text: mneme_core::SourcePin) {
        let mut lineage = std::collections::BTreeSet::new();
        let mut visited = std::collections::BTreeSet::new();
        let mut next = Some(text);
        while let Some(pin) = next {
            if !visited.insert(pin) {
                break;
            }
            if visited.len() > super::SOURCE_ANCESTRY_BOUND {
                self.is_lineage_cut = true;
                return;
            }
            lineage.insert(pin.source());
            next = view
                .source_at(pin.source(), pin.revision())
                .ok()
                .and_then(|source| source.derived_from);
        }
        for source in lineage {
            self.lineage
                .entry(source)
                .or_default()
                .insert(text.source());
        }
    }

    fn add_run(&mut self, run: &mneme_memory::RecognitionRunView) {
        let record = run.record.record_id;
        self.runs
            .insert(record, (run.output.source(), run.input.source()));
        self.outputs
            .entry(run.output.source())
            .or_default()
            .insert(record);
    }

    fn remove_run(&mut self, record: mneme_core::RecordId) {
        let Some((output, _)) = self.runs.remove(&record) else {
            return;
        };
        if let Some(runs) = self.outputs.get_mut(&output) {
            runs.remove(&record);
            if runs.is_empty() {
                self.outputs.remove(&output);
            }
        }
    }

    /// The captures `text` is a candidate output of, through any run.
    fn captures_of_text(
        &self,
        text: mneme_core::RecordId,
    ) -> std::collections::BTreeSet<mneme_core::RecordId> {
        self.outputs
            .get(&text)
            .into_iter()
            .flatten()
            .filter_map(|run| self.runs.get(run).map(|(_, capture)| *capture))
            .collect()
    }

    /// The captures whose selection or text a change to `record` may
    /// change: as a candidate text, a run, a segment, a source a segment is
    /// located through, or a source in a candidate text's lineage.
    pub(super) fn captures_reached(
        &self,
        record: mneme_core::RecordId,
    ) -> std::collections::BTreeSet<mneme_core::RecordId> {
        let mut captures = self.captures_of_text(record);
        if let Some((output, capture)) = self.runs.get(&record) {
            captures.insert(*capture);
            captures.extend(self.captures_of_text(*output));
        }
        if let Some(text) = self.segments.get(&record) {
            captures.extend(self.captures_of_text(*text));
        }
        captures.extend(self.through.get(&record).into_iter().flatten().copied());
        for text in self.lineage.get(&record).into_iter().flatten() {
            captures.extend(self.captures_of_text(*text));
        }
        captures
    }

    /// Whether any map names `record`.
    pub(super) fn knows(&self, record: mneme_core::RecordId) -> bool {
        self.runs.contains_key(&record)
            || self.outputs.contains_key(&record)
            || self.segments.contains_key(&record)
            || self.through.contains_key(&record)
            || self.lineage.contains_key(&record)
    }

    /// The maps after `changes`, read from the changed records alone and
    /// shared unchanged when no run or segment changed. A run or segment
    /// that cannot be read is skipped, as the engine skips it when it
    /// selects recognized text. The location chains of the segments added
    /// are not followed here: a segment located on media other than its
    /// capture leaves the chains unknown. Nor is the lineage of a run's
    /// text: the run schedules the notes embedding its capture, and the
    /// view those notes are read through indexes it.
    pub(super) fn after(
        media: &std::sync::Arc<MediaReaders>,
        changes: &mneme_store::RevisionDelta,
    ) -> std::sync::Arc<MediaReaders> {
        let is_recognition = |kind: mneme_core::RecordKind| {
            matches!(
                kind,
                mneme_core::RecordKind::RecognitionRun | mneme_core::RecordKind::RecognitionSegment
            )
        };
        let changed = changes
            .removed
            .iter()
            .map(|record| record.kind)
            .chain(changes.added.iter().map(|record| record.kind))
            .any(is_recognition);
        if !changed {
            return std::sync::Arc::clone(media);
        }
        let mut next = (**media).clone();
        for record in &changes.removed {
            if record.kind == mneme_core::RecordKind::RecognitionRun {
                next.remove_run(record.record_id);
            } else if record.kind == mneme_core::RecordKind::RecognitionSegment {
                next.segments.remove(&record.record_id);
            }
        }
        for record in changes
            .added
            .iter()
            .filter(|record| record.kind == mneme_core::RecordKind::RecognitionRun)
        {
            if let Ok(run) = mneme_memory::RecognitionRunView::parse(record.clone()) {
                next.add_run(&run);
            }
        }
        for record in changes
            .added
            .iter()
            .filter(|record| record.kind == mneme_core::RecordKind::RecognitionSegment)
        {
            let Ok(segment) = mneme_memory::RecognitionSegmentView::parse(record.clone()) else {
                continue;
            };
            let text = segment.text_source.source();
            next.segments.insert(record.record_id, text);
            if !next
                .captures_of_text(text)
                .contains(&segment.media_source.source())
            {
                next.chains_known = false;
            }
        }
        std::sync::Arc::new(next)
    }
}

/// The sources a segment located on `media` is mapped through toward its
/// capture, as [`mneme_memory::View::location_on_capture`] walks them: the
/// media itself, then each processed derivative's origin, up to the first
/// step the view cannot read, which is kept too since a change to it may
/// make the walk go on.
fn location_chain(
    view: &mneme_memory::View,
    media: mneme_core::SourcePin,
) -> std::collections::BTreeSet<mneme_core::RecordId> {
    let mut chain = std::collections::BTreeSet::new();
    let mut pin = media;
    for _ in 0..=super::MEDIA_TRANSFORM_STEPS {
        chain.insert(pin.source());
        match view
            .source_at(pin.source(), pin.revision())
            .ok()
            .and_then(|step| step.derived_from)
        {
            Some(parent) => pin = parent,
            None => break,
        }
    }
    chain
}
